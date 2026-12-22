import type { JSX } from "nsh";
import { t } from "nsh/i18n";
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
  const log = signal(
    t("showcase.p2.highlights.log_initial", { version: "0.5.0" }),
  );
  const openAt = (page: number) => {
    index.set(page);
    open.set(true);
    log.set(
      t("showcase.p2.highlights.log_open", {
        version: "0.5.0",
        page: page + 1,
        total: 4,
      }),
    );
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p2.highlights.open_page", { page: 1 })}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p2.highlights.open_page_accessibility", {
            page: 1,
          })}
          onPress={() => openAt(0)}
        />
        <Button
          label={t("showcase.p2.highlights.open_page", { page: 2 })}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p2.highlights.open_page_accessibility", {
            page: 2,
          })}
          onPress={() => openAt(1)}
        />
        <Button
          label={t("showcase.p2.highlights.open_last")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p2.highlights.open_last_accessibility")}
          onPress={() => openAt(3)}
        />
        <Button
          label={t("showcase.p2.highlights.reset_hidden")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.highlights.reset_hidden_accessibility",
          )}
          onPress={() => {
            hideVersion.set(false);
            log.set(t("showcase.p2.highlights.log_reset"));
          }}
        />
        <Badge
          label={
            hideVersion()
              ? t("showcase.p2.highlights.badge_hidden_checked")
              : t("showcase.p2.highlights.badge_hidden_unchecked")
          }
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
          log.set(
            t("showcase.p2.highlights.log_page", {
              page: next + 1,
              total: 4,
            }),
          );
        }}
        onHideVersion={(version) => {
          hideVersion.set(true);
          log.set(
            t("showcase.p2.highlights.log_hide_version", { version }),
          );
        }}
        onDismiss={(version) =>
          log.set(t("showcase.p2.highlights.log_dismiss", { version }))
        }
        onOpenChange={(next) => {
          open.set(next);
          if (!next) {
            log.set(t("showcase.p2.highlights.log_closed"));
          }
        }}
      />
      <Case
        label={t("showcase.p2.highlights.case_empty_label")}
        note={t("showcase.p2.highlights.case_empty_note")}
      >
        <HighlightsDialog open={true} releases={[]} />
        <Text class="font-mono text-[11px] text-muted-foreground">
          {t("showcase.p2.highlights.case_empty_text")}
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
  const log = signal(t("showcase.p2.recovery.log_initial"));
  let timer: number | null = null;
  cleanup(() => {
    if (timer !== null) {
      clearTimeout(timer);
    }
  });
  const current = () => live() ?? crashView;
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Case
        label={t("showcase.p2.recovery.case_interactive_label")}
        note={t("showcase.p2.recovery.case_interactive_note")}
      >
        <Bar>
          <Button
            label={t("showcase.p2.recovery.btn_empty")}
            variant="ghost"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.recovery.btn_empty_accessibility",
            )}
            onPress={() => {
              live.set(null);
              log.set(t("showcase.p2.recovery.log_empty"));
            }}
          />
          <Button
            label={t("showcase.p2.recovery.btn_crash")}
            variant="outline"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.recovery.btn_crash_accessibility",
            )}
            onPress={() => {
              live.set(crashView);
              log.set(t("showcase.p2.recovery.log_crash"));
            }}
          />
          <Button
            label={t("showcase.p2.recovery.btn_corrupt")}
            variant="outline"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.recovery.btn_corrupt_accessibility",
            )}
            onPress={() => {
              live.set(corruptView);
              log.set(t("showcase.p2.recovery.log_corrupt"));
            }}
          />
          <Button
            label={t("showcase.p2.recovery.btn_no_backup")}
            variant="outline"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.recovery.btn_no_backup_accessibility",
            )}
            onPress={() => {
              live.set({
                ...corruptView,
                backupAvailable: false,
                backupReason: "没有可用备份，无法从备份恢复",
              });
              log.set(t("showcase.p2.recovery.log_no_backup"));
            }}
          />
        </Bar>
        <RecoveryCard
          view={live}
          onRecover={() => {
            const base = current();
            live.set({ ...base, state: "recovering", error: null });
            log.set(t("showcase.p2.recovery.log_recover"));
            if (timer !== null) {
              clearTimeout(timer);
            }
            timer = setTimeout(() => {
              live.set({
                ...base,
                state: "recovered",
                recoveredLabel: "来自备份 14:02",
              });
              log.set(t("showcase.p2.recovery.log_recovered"));
            }, 500);
          }}
          onReset={() => {
            const base = current();
            live.set({
              ...base,
              state: "recovered",
              recoveredLabel: "已重置为默认",
            });
            log.set(t("showcase.p2.recovery.log_reset"));
          }}
          onExport={() => {
            const base = current();
            live.set({ ...base, state: "exporting" });
            log.set(t("showcase.p2.recovery.log_export"));
            if (timer !== null) {
              clearTimeout(timer);
            }
            timer = setTimeout(() => {
              live.set({ ...base, state: "idle" });
              log.set(t("showcase.p2.recovery.log_exported"));
            }, 500);
          }}
          onOpenDataDir={() => log.set(t("showcase.p2.recovery.log_open_data_dir"))}
          onViewDiagnostics={() => log.set(t("showcase.p2.recovery.log_diagnostics"))}
        />
        <Log>{log()}</Log>
      </Case>
      <Grid>
        <Case
          label={t("showcase.p2.recovery.case_crash_label")}
          note={t("showcase.p2.recovery.case_crash_note")}
        >
          <RecoveryCard view={crashView} />
        </Case>
        <Case
          label={t("showcase.p2.recovery.case_corrupt_label")}
          note={t("showcase.p2.recovery.case_corrupt_note")}
        >
          <RecoveryCard view={corruptView} />
        </Case>
      </Grid>
      <Grid>
        <Case
          label={t("showcase.p2.recovery.case_recovered_label")}
          note={t("showcase.p2.recovery.case_recovered_note")}
        >
          <RecoveryCard
            view={{
              ...crashView,
              state: "recovered",
              recoveredLabel: "来自备份 14:02",
            }}
            onViewDiagnostics={() => {}}
          />
        </Case>
        <Case
          label={t("showcase.p2.recovery.case_failed_label")}
          note={t("showcase.p2.recovery.case_failed_note")}
        >
          <RecoveryCard
            view={{
              ...corruptView,
              state: "failed",
              error: "备份校验失败：checksum 不匹配",
            }}
          />
        </Case>
      </Grid>
      <Case
        label={t("showcase.p2.recovery.case_empty_label")}
        note={t("showcase.p2.recovery.case_empty_note")}
      >
        <RecoveryCard view={null} />
        <Text class="font-mono text-[11px] text-muted-foreground">
          {t("showcase.p2.recovery.case_empty_text")}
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
  const log = signal(t("showcase.p2.incoming.log_initial"));
  const longBody =
    "PR #128 的 review 已更新：word_count 的边界用例补好了，请查看 diff。\n\n另外 checks 里 cargo clippy 已经通过；可以合并前再看一眼分支与 base。";
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Case
        label={t("showcase.p2.incoming.case_interactive_label")}
        note={t("showcase.p2.incoming.case_interactive_note")}
      >
        <Bar>
          <Button
            label={t("showcase.p2.incoming.btn_long_body")}
            variant="outline"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.incoming.btn_long_body_accessibility",
            )}
            onPress={() => {
              message.set({ ...(message() ?? { sender: "alice", body: "" }), body: longBody });
              log.set(t("showcase.p2.incoming.log_body"));
            }}
          />
          <Button
            label={t("showcase.p2.incoming.btn_unread")}
            variant="outline"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.incoming.btn_unread_accessibility",
            )}
            onPress={() => {
              message.set({ ...(message() ?? { sender: "alice", body: longBody }), unread: true });
              log.set(t("showcase.p2.incoming.log_state_unread"));
            }}
          />
          <Button
            label={t("showcase.p2.incoming.btn_read")}
            variant="outline"
            size="xs"
            accessibilityLabel={t("showcase.p2.incoming.btn_read_accessibility")}
            onPress={() => {
              message.set({ ...(message() ?? { sender: "alice", body: longBody }), unread: false });
              log.set(t("showcase.p2.incoming.log_state_read"));
            }}
          />
          <Button
            label={t("showcase.p2.incoming.btn_empty_body")}
            variant="ghost"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.incoming.btn_empty_body_accessibility",
            )}
            onPress={() => {
              message.set({ sender: "alice", body: "", time: "14:02" });
              log.set(t("showcase.p2.incoming.log_empty"));
            }}
          />
          <Button
            label={t("showcase.p2.incoming.btn_restore")}
            variant="ghost"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.incoming.btn_restore_accessibility",
            )}
            onPress={() => {
              message.set({
                sender: "alice",
                body: longBody,
                time: "14:02",
                unread: true,
              });
              expanded.set(false);
              log.set(t("showcase.p2.incoming.log_restore"));
            }}
          />
        </Bar>
        <IncomingMessageRow
          message={message}
          expanded={expanded}
          onExpandedChange={(next) => {
            expanded.set(next);
            log.set(
              next
                ? t("showcase.p2.incoming.log_expand")
                : t("showcase.p2.incoming.log_collapse"),
            );
          }}
          onMarkRead={() => {
            const current = message();
            if (current) {
              message.set({ ...current, unread: false });
              log.set(t("showcase.p2.incoming.log_mark_read"));
            }
          }}
          onOpen={() => log.set(t("showcase.p2.incoming.log_open"))}
        />
        <Log>{log()}</Log>
      </Case>
      <Grid>
        <Case
          label={t("showcase.p2.incoming.case_collapsed_label")}
          note={t("showcase.p2.incoming.case_collapsed_note")}
        >
          <IncomingMessageRow
            message={{
              sender: "bob",
              body: "构建完成，可以合并了。",
              time: "13:41",
              unread: false,
            }}
          />
        </Case>
        <Case
          label={t("showcase.p2.incoming.case_expanded_label")}
          note={t("showcase.p2.incoming.case_expanded_note")}
        >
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
        <Case
          label={t("showcase.p2.incoming.case_empty_label")}
          note={t("showcase.p2.incoming.case_empty_note")}
        >
          <IncomingMessageRow message={{ sender: "alice", body: "" }} />
          <Text class="font-mono text-[11px] text-muted-foreground">
            {t("showcase.p2.incoming.case_empty_text")}
          </Text>
        </Case>
        <Case
          label={t("showcase.p2.incoming.case_no_open_label")}
          note={t("showcase.p2.incoming.case_no_open_note")}
        >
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
  const log = signal(t("showcase.p2.review.log_initial"));
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Case
        label={t("showcase.p2.review.case_interactive_label")}
        note={t("showcase.p2.review.case_interactive_note")}
      >
        <Bar>
          <Button
            label={t("showcase.p2.review.btn_mergeable")}
            variant="outline"
            size="xs"
            accessibilityLabel={t("showcase.p2.review.btn_mergeable_accessibility")}
            onPress={() => {
              view.set(reviewMergeable);
              log.set(t("showcase.p2.review.log_view_mergeable"));
            }}
          />
          <Button
            label={t("showcase.p2.review.btn_conflict")}
            variant="outline"
            size="xs"
            accessibilityLabel={t("showcase.p2.review.btn_conflict_accessibility")}
            onPress={() => {
              view.set(reviewConflict);
              log.set(t("showcase.p2.review.log_view_conflict"));
            }}
          />
          <Button
            label={t("showcase.p2.review.btn_running")}
            variant="outline"
            size="xs"
            accessibilityLabel={t("showcase.p2.review.btn_running_accessibility")}
            onPress={() => {
              view.set(reviewRunning);
              log.set(t("showcase.p2.review.log_view_running"));
            }}
          />
          <Button
            label={t("showcase.p2.review.btn_readonly")}
            variant="outline"
            size="xs"
            accessibilityLabel={t("showcase.p2.review.btn_readonly_accessibility")}
            onPress={() => {
              view.set({ ...reviewMergeable, readOnly: true });
              log.set(t("showcase.p2.review.log_view_readonly"));
            }}
          />
          <Button
            label={t("showcase.p2.review.btn_unlinked")}
            variant="ghost"
            size="xs"
            accessibilityLabel={t("showcase.p2.review.btn_unlinked_accessibility")}
            onPress={() => {
              view.set(null);
              log.set(t("showcase.p2.review.log_view_unlinked"));
            }}
          />
        </Bar>
        <ReviewHeader
          view={view}
          onOpen={() => log.set(t("showcase.p2.review.log_open"))}
          onCopyLink={() => log.set(t("showcase.p2.review.log_copy"))}
        />
        <Log>{log()}</Log>
      </Case>
      <Grid>
        <Case
          label={t("showcase.p2.review.case_conflict_label")}
          note={t("showcase.p2.review.case_conflict_note")}
        >
          <ReviewHeader view={reviewConflict} onOpen={() => {}} onCopyLink={() => {}} />
        </Case>
        <Case
          label={t("showcase.p2.review.case_long_label")}
          note={t("showcase.p2.review.case_long_note")}
        >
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
        <Case
          label={t("showcase.p2.review.case_unlinked_label")}
          note={t("showcase.p2.review.case_unlinked_note")}
        >
          <ReviewHeader view={null} />
        </Case>
        <Case
          label={t("showcase.p2.review.case_readonly_label")}
          note={t("showcase.p2.review.case_readonly_note")}
        >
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
  const log = signal(t("showcase.p2.session_fork.log_initial"));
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
        ? t("showcase.p2.session_fork.log_no_context")
        : options.failed
          ? t("showcase.p2.session_fork.log_open_failed")
          : options.busy
            ? t("showcase.p2.session_fork.log_open_busy")
            : options.git === false
              ? t("showcase.p2.session_fork.log_open_no_git")
              : t("showcase.p2.session_fork.log_open_default"),
    );
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p2.session_fork.btn_default")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.session_fork.btn_default_accessibility",
          )}
          onPress={() => openWith({})}
        />
        <Button
          label={t("showcase.p2.session_fork.btn_no_git")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.session_fork.btn_no_git_accessibility",
          )}
          onPress={() => openWith({ git: false })}
        />
        <Button
          label={t("showcase.p2.session_fork.btn_busy")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.session_fork.btn_busy_accessibility",
          )}
          onPress={() => openWith({ busy: true })}
        />
        <Button
          label={t("showcase.p2.session_fork.btn_failed")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.session_fork.btn_failed_accessibility",
          )}
          onPress={() => openWith({ failed: true })}
        />
        <Button
          label={t("showcase.p2.session_fork.btn_empty")}
          variant="ghost"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.session_fork.btn_empty_accessibility",
          )}
          onPress={() => openWith({ empty: true })}
        />
        <Button
          label={t("showcase.p2.session_fork.btn_outcome", {
            result: failNext()
              ? t("showcase.p2.common.failed")
              : t("showcase.p2.common.succeeded"),
          })}
          variant="ghost"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.session_fork.btn_outcome_accessibility",
          )}
          onPress={() => {
            failNext.set(!failNext());
            log.set(
              t("showcase.p2.session_fork.log_outcome", {
                result: failNext()
                  ? t("showcase.p2.common.failed")
                  : t("showcase.p2.common.succeeded"),
              }),
            );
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
            log.set(t("showcase.p2.session_fork.log_closed"));
          }
        }}
        onSubmit={(request: ForkRequest) => {
          log.set(
            t("showcase.p2.session_fork.log_submit", {
              scope: request.scope,
              name: request.name,
              destination: request.destination,
            }),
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
              log.set(t("showcase.p2.session_fork.log_failed"));
            }, 400);
            return;
          }
          open.set(false);
          log.set(
            t("showcase.p2.session_fork.log_created", {
              name: request.name,
              destination: request.destination,
            }),
          );
        }}
      />
      <Case
        label={t("showcase.p2.session_fork.case_empty_label")}
        note={t("showcase.p2.session_fork.case_empty_note")}
      >
        <SessionForkDialog open={true} message={null} />
        <Text class="font-mono text-[11px] text-muted-foreground">
          {t("showcase.p2.session_fork.case_empty_text")}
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
  const log = signal(t("showcase.p2.worktree.log_initial"));
  let timer: number | null = null;
  cleanup(() => {
    if (timer !== null) {
      clearTimeout(timer);
    }
  });
  return (
    <View class="flex w-full min-w-0 flex-col gap-3">
      <Case
        label={t("showcase.p2.worktree.case_interactive_label")}
        note={t("showcase.p2.worktree.case_interactive_note")}
      >
        <Bar>
          <Button
            label={t("showcase.p2.worktree.btn_clean")}
            variant="outline"
            size="xs"
            accessibilityLabel={t("showcase.p2.worktree.btn_clean_accessibility")}
            onPress={() => {
              worktree.set(cleanWorktree);
              log.set(t("showcase.p2.worktree.log_state_clean"));
            }}
          />
          <Button
            label={t("showcase.p2.worktree.btn_dirty")}
            variant="outline"
            size="xs"
            accessibilityLabel={t("showcase.p2.worktree.btn_dirty_accessibility")}
            onPress={() => {
              worktree.set({
                ...cleanWorktree,
                dirty: true,
                dirtyLabel: "有未提交改动",
              });
              log.set(t("showcase.p2.worktree.log_state_dirty"));
            }}
          />
          <Button
            label={t("showcase.p2.worktree.btn_running_sessions")}
            variant="outline"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.worktree.btn_running_sessions_accessibility",
            )}
            onPress={() => {
              worktree.set({ ...cleanWorktree, runningSessions: 2 });
              log.set(t("showcase.p2.worktree.log_state_sessions"));
            }}
          />
          <Button
            label={t("showcase.p2.worktree.btn_merging")}
            variant="outline"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.worktree.btn_merging_accessibility",
            )}
            onPress={() => {
              worktree.set({ ...cleanWorktree, merging: true });
              log.set(t("showcase.p2.worktree.log_state_merging"));
            }}
          />
          <Button
            label={t("showcase.p2.worktree.btn_removing")}
            variant="outline"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.worktree.btn_removing_accessibility",
            )}
            onPress={() => {
              worktree.set({ ...cleanWorktree, removing: true });
              log.set(t("showcase.p2.worktree.log_state_removing"));
            }}
          />
          <Button
            label={t("showcase.p2.worktree.btn_merge_failed")}
            variant="outline"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.worktree.btn_merge_failed_accessibility",
            )}
            onPress={() => {
              worktree.set({
                ...cleanWorktree,
                error: "合并失败：main 已前进，需先 rebase",
              });
              log.set(t("showcase.p2.worktree.log_state_error"));
            }}
          />
          <Button
            label={t("showcase.p2.worktree.btn_main_workspace")}
            variant="ghost"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.worktree.btn_main_workspace_accessibility",
            )}
            onPress={() => {
              worktree.set(null);
              log.set(t("showcase.p2.worktree.log_state_main"));
            }}
          />
          <Button
            label={t("showcase.p2.worktree.btn_outcome", {
              result: mergeFails()
                ? t("showcase.p2.common.failed")
                : t("showcase.p2.common.succeeded"),
            })}
            variant="ghost"
            size="xs"
            accessibilityLabel={t(
              "showcase.p2.worktree.btn_outcome_accessibility",
            )}
            onPress={() => {
              mergeFails.set(!mergeFails());
              log.set(
                t("showcase.p2.worktree.log_outcome", {
                  result: mergeFails()
                    ? t("showcase.p2.common.failed")
                    : t("showcase.p2.common.succeeded"),
                }),
              );
            }}
          />
        </Bar>
        <WorktreeBadge
          worktree={worktree}
          onMerge={() => {
            const current = worktree() ?? cleanWorktree;
            worktree.set({ ...current, merging: true, error: null, notice: null });
            log.set(t("showcase.p2.worktree.log_merge"));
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
                log.set(t("showcase.p2.worktree.log_merge_failed"));
              } else {
                worktree.set({
                  ...current,
                  merging: false,
                  notice: "已合并到 main",
                });
                log.set(t("showcase.p2.worktree.log_merged"));
              }
            }, 500);
          }}
          onRemove={() => {
            const current = worktree() ?? cleanWorktree;
            worktree.set({ ...current, removing: true, error: null, notice: null });
            log.set(t("showcase.p2.worktree.log_remove"));
            if (timer !== null) {
              clearTimeout(timer);
            }
            timer = setTimeout(() => {
              worktree.set({
                ...current,
                removing: false,
                notice: "已移除工作树",
              });
              log.set(t("showcase.p2.worktree.log_removed"));
            }, 500);
          }}
          onCopyPath={(path) =>
            log.set(t("showcase.p2.worktree.log_copy_path", { path }))
          }
        />
        <Log>{log()}</Log>
      </Case>
      <Grid>
        <Case
          label={t("showcase.p2.worktree.case_dirty_label")}
          note={t("showcase.p2.worktree.case_dirty_note")}
        >
          <WorktreeBadge
            worktree={{
              ...cleanWorktree,
              dirty: true,
              dirtyLabel: "有未提交改动",
            }}
          />
        </Case>
        <Case
          label={t("showcase.p2.worktree.case_long_path_label")}
          note={t("showcase.p2.worktree.case_long_path_note")}
        >
          <WorktreeBadge
            worktree={{
              branch: "feat/very-long-worktree-branch-name",
              path: "/home/nevermore/orca/workspaces/dot-code/worktrees/very-long-worktree-branch-name",
              shortPath: null,
            }}
          />
        </Case>
      </Grid>
      <Case
        label={t("showcase.p2.worktree.case_main_label")}
        note={t("showcase.p2.worktree.case_main_note")}
      >
        <WorktreeBadge worktree={null} />
        <Text class="font-mono text-[11px] text-muted-foreground">
          {t("showcase.p2.worktree.case_main_text")}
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
  const log = signal(t("showcase.p2.git_action_menu.log_initial"));
  const finish = (label: string) => {
    const base = view();
    if (failNext()) {
      view.set({
        ...base,
        running: null,
        notice: null,
        error: t("showcase.p2.git_action_menu.error", { action: label }),
      });
      log.set(t("showcase.p2.git_action_menu.log_failed", { action: label }));
    } else {
      view.set({
        ...base,
        running: null,
        error: null,
        notice: t("showcase.p2.git_action_menu.success", { action: label }),
      });
      log.set(t("showcase.p2.git_action_menu.log_ok", { action: label }));
    }
  };
  const run = (action: "fetch" | "pull" | "push" | "stash", label: string) => {
    view.set({ ...view(), running: action, notice: null, error: null });
    log.set(t("showcase.p2.git_action_menu.log_run", { action: label }));
    finish(label);
  };
  const preset = (next: GitMenuView, note: string) => {
    view.set(next);
    log.set(t("showcase.p2.git_action_menu.log_preset", { note }));
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p2.git_action_menu.btn_default")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.git_action_menu.btn_default_accessibility",
          )}
          onPress={() =>
            preset(gitDefault, t("showcase.p2.git_action_menu.note_default"))
          }
        />
        <Button
          label={t("showcase.p2.git_action_menu.btn_non_ff")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.git_action_menu.btn_non_ff_accessibility",
          )}
          onPress={() =>
            preset(
              {
                ...gitDefault,
                canFastForwardPull: false,
                pullReason: "当前分支需 rebase/merge",
              },
              t("showcase.p2.git_action_menu.note_non_ff"),
            )
          }
        />
        <Button
          label={t("showcase.p2.git_action_menu.btn_no_remote")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.git_action_menu.btn_no_remote_accessibility",
          )}
          onPress={() =>
            preset(
              { ...gitDefault, hasRemote: false },
              t("showcase.p2.git_action_menu.note_no_remote"),
            )
          }
        />
        <Button
          label={t("showcase.p2.git_action_menu.btn_no_git")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.git_action_menu.btn_no_git_accessibility",
          )}
          onPress={() =>
            preset(
              { ...gitDefault, isRepo: false },
              t("showcase.p2.git_action_menu.note_no_git"),
            )
          }
        />
        <Button
          label={t("showcase.p2.git_action_menu.btn_running")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.git_action_menu.btn_running_accessibility",
          )}
          onPress={() =>
            preset(
              { ...gitDefault, running: "push" },
              t("showcase.p2.git_action_menu.note_running"),
            )
          }
        />
        <Button
          label={t("showcase.p2.git_action_menu.btn_success")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.git_action_menu.btn_success_accessibility",
          )}
          onPress={() =>
            preset(
              { ...gitDefault, notice: "Push 完成" },
              t("showcase.p2.git_action_menu.note_success"),
            )
          }
        />
        <Button
          label={t("showcase.p2.git_action_menu.btn_failed")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.git_action_menu.btn_failed_accessibility",
          )}
          onPress={() =>
            preset(
              { ...gitDefault, error: "rejected: non-fast-forward" },
              t("showcase.p2.git_action_menu.note_failed"),
            )
          }
        />
        <Button
          label={t("showcase.p2.git_action_menu.btn_readonly")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.git_action_menu.btn_readonly_accessibility",
          )}
          onPress={() =>
            preset(
              { ...gitDefault, readOnly: true },
              t("showcase.p2.git_action_menu.note_readonly"),
            )
          }
        />
        <Button
          label={t("showcase.p2.git_action_menu.btn_outcome", {
            result: failNext()
              ? t("showcase.p2.common.failed")
              : t("showcase.p2.common.succeeded"),
          })}
          variant="ghost"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.git_action_menu.btn_outcome_accessibility",
          )}
          onPress={() => {
            failNext.set(!failNext());
            log.set(
              t("showcase.p2.git_action_menu.log_outcome", {
                result: failNext()
                  ? t("showcase.p2.common.failed")
                  : t("showcase.p2.common.succeeded"),
              }),
            );
          }}
        />
      </Bar>
      <GitActionMenu
        view={view}
        onFetch={() => run("fetch", t("showcase.p2.git_action_menu.action.fetch"))}
        onPull={() => run("pull", t("showcase.p2.git_action_menu.action.pull"))}
        onPush={() => run("push", t("showcase.p2.git_action_menu.action.push"))}
        onStash={() => run("stash", t("showcase.p2.git_action_menu.action.stash"))}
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
  const log = signal(t("showcase.p2.commit_box.log_initial"));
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
    log.set(t("showcase.p2.commit_box.log_preset", { note }));
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p2.commit_box.btn_ready")}
          variant="outline"
          size="xs"
          accessibilityLabel={t("showcase.p2.commit_box.btn_ready_accessibility")}
          onPress={() => {
            message.set("fix(ui): add P2 project components");
            setView(
              { unstagedCount: 2 },
              t("showcase.p2.commit_box.note_ready"),
            );
          }}
        />
        <Button
          label={t("showcase.p2.commit_box.btn_empty_staged")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.commit_box.btn_empty_staged_accessibility",
          )}
          onPress={() =>
            setView(
              { stagedCount: 0, additions: 0, deletions: 0 },
              t("showcase.p2.commit_box.note_empty_staged"),
            )
          }
        />
        <Button
          label={t("showcase.p2.commit_box.btn_empty_message")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.commit_box.btn_empty_message_accessibility",
          )}
          onPress={() => {
            message.set("");
            log.set(
              t("showcase.p2.commit_box.log_preset", {
                note: t("showcase.p2.commit_box.note_empty_message"),
              }),
            );
          }}
        />
        <Button
          label={t("showcase.p2.commit_box.btn_long_first_line")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.commit_box.btn_long_first_line_accessibility",
          )}
          onPress={() => {
            message.set(`feat(ui): ${"a".repeat(70)}`);
            log.set(
              t("showcase.p2.commit_box.log_preset", {
                note: t("showcase.p2.commit_box.note_long_line"),
              }),
            );
          }}
        />
        <Button
          label={t("showcase.p2.commit_box.btn_conflict")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.commit_box.btn_conflict_accessibility",
          )}
          onPress={() =>
            setView(
              { conflict: true },
              t("showcase.p2.commit_box.note_conflict"),
            )
          }
        />
        <Button
          label={t("showcase.p2.commit_box.btn_submitting")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.commit_box.btn_submitting_accessibility",
          )}
          onPress={() =>
            setView(
              { submitting: true },
              t("showcase.p2.commit_box.note_submitting"),
            )
          }
        />
        <Button
          label={t("showcase.p2.commit_box.btn_success_undo")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.commit_box.btn_success_undo_accessibility",
          )}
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
              t("showcase.p2.commit_box.note_success_undo"),
            )
          }
        />
        <Button
          label={t("showcase.p2.commit_box.btn_undo_expired")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.commit_box.btn_undo_expired_accessibility",
          )}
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
              t("showcase.p2.commit_box.note_undo_expired"),
            )
          }
        />
        <Button
          label={t("showcase.p2.commit_box.btn_failed")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.commit_box.btn_failed_accessibility",
          )}
          onPress={() =>
            setView(
              { error: "pre-commit hook 失败：cargo fmt --check" },
              t("showcase.p2.commit_box.note_failed"),
            )
          }
        />
        <Button
          label={t("showcase.p2.commit_box.btn_no_git")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.commit_box.btn_no_git_accessibility",
          )}
          onPress={() =>
            setView(
              { isRepo: false },
              t("showcase.p2.commit_box.note_no_git"),
            )
          }
        />
        <Button
          label={t("showcase.p2.commit_box.btn_outcome", {
            result:
              outcome() === "ok"
                ? t("showcase.p2.common.succeeded")
                : t("showcase.p2.common.failed"),
          })}
          variant="ghost"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.commit_box.btn_outcome_accessibility",
          )}
          onPress={() => {
            outcome.set(outcome() === "ok" ? "fail" : "ok");
            log.set(
              t("showcase.p2.commit_box.log_outcome", {
                result:
                  outcome() === "ok"
                    ? t("showcase.p2.common.succeeded")
                    : t("showcase.p2.common.failed"),
              }),
            );
          }}
        />
      </Bar>
      <CommitBox
        view={view}
        message={message}
        onMessageChange={(value) => {
          message.set(value);
          log.set(
            t("showcase.p2.commit_box.log_edit", {
              count: value.split("\n")[0]?.length ?? 0,
            }),
          );
        }}
        onSubmit={(value) => {
          const base = view();
          view.set({ ...base, submitting: true, error: null, notice: null });
          log.set(
            t("showcase.p2.commit_box.log_submit", {
              message: value.slice(0, 32),
            }),
          );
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
              log.set(t("showcase.p2.commit_box.log_failed"));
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
              log.set(t("showcase.p2.commit_box.log_committed"));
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
          log.set(t("showcase.p2.commit_box.log_undo"));
        }}
        onViewUnstaged={() => log.set(t("showcase.p2.commit_box.log_view_unstaged"))}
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
  const log = signal(t("showcase.p2.tool_permissions_table.log_initial"));
  let timer: number | null = null;
  cleanup(() => {
    if (timer !== null) {
      clearTimeout(timer);
    }
  });
  const preset = (next: ToolPermissionRow[], note: string) => {
    rows.set(next);
    log.set(t("showcase.p2.tool_permissions_table.log_preset", { note }));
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
    log.set(
      t("showcase.p2.tool_permissions_table.log_change", { tool, effect }),
    );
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
        log.set(t("showcase.p2.tool_permissions_table.log_failed"));
      } else {
        rows.set(
          before.map((row) =>
            row.tool === tool
              ? { ...row, effect, saving: false, error: null }
              : row,
          ),
        );
        log.set(
          t("showcase.p2.tool_permissions_table.log_saved", { tool, effect }),
        );
      }
    }, 400);
  };
  return (
    <View class="flex w-full min-w-0 flex-col gap-2">
      <Bar>
        <Button
          label={t("showcase.p2.tool_permissions_table.btn_default")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.tool_permissions_table.btn_default_accessibility",
          )}
          onPress={() =>
            preset(
              basePermissionRows,
              t("showcase.p2.tool_permissions_table.note_default"),
            )
          }
        />
        <Button
          label={t("showcase.p2.tool_permissions_table.btn_readonly_lock")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.tool_permissions_table.btn_readonly_lock_accessibility",
          )}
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
              t("showcase.p2.tool_permissions_table.note_readonly_lock"),
            )
          }
        />
        <Button
          label={t("showcase.p2.tool_permissions_table.btn_saving")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.tool_permissions_table.btn_saving_accessibility",
          )}
          onPress={() =>
            preset(
              basePermissionRows.map((row) =>
                row.tool === "write" ? { ...row, saving: true } : row,
              ),
              t("showcase.p2.tool_permissions_table.note_saving"),
            )
          }
        />
        <Button
          label={t("showcase.p2.tool_permissions_table.btn_save_failed")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.tool_permissions_table.btn_save_failed_accessibility",
          )}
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
              t("showcase.p2.tool_permissions_table.note_save_failed"),
            )
          }
        />
        <Button
          label={t("showcase.p2.tool_permissions_table.btn_dangerous_allow")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.tool_permissions_table.btn_dangerous_allow_accessibility",
          )}
          onPress={() =>
            preset(
              basePermissionRows.map((row) =>
                row.tool === "shell" ? { ...row, effect: "allow" } : row,
              ),
              t("showcase.p2.tool_permissions_table.note_dangerous_allow"),
            )
          }
        />
        <Button
          label={t("showcase.p2.tool_permissions_table.btn_empty")}
          variant="outline"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.tool_permissions_table.btn_empty_accessibility",
          )}
          onPress={() =>
            preset([], t("showcase.p2.tool_permissions_table.note_empty"))
          }
        />
        <Button
          label={t("showcase.p2.tool_permissions_table.btn_web_outcome", {
            result: failWeb()
              ? t("showcase.p2.common.failed")
              : t("showcase.p2.common.succeeded"),
          })}
          variant="ghost"
          size="xs"
          accessibilityLabel={t(
            "showcase.p2.tool_permissions_table.btn_web_outcome_accessibility",
          )}
          onPress={() => {
            failWeb.set(!failWeb());
            log.set(
              t("showcase.p2.tool_permissions_table.log_outcome", {
                result: failWeb()
                  ? t("showcase.p2.common.failed")
                  : t("showcase.p2.common.succeeded"),
              }),
            );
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
            {t("showcase.p2.header.heading")}
          </Text>
          <Badge label={t("showcase.p2.header.badge_glyph")} variant="accent" />
          <Badge label={t("showcase.p2.header.badge_themes")} variant="outline" />
        </View>
        <Text class="font-mono text-[13px] leading-relaxed text-foreground">
          {t("showcase.p2.header.summary")}
        </Text>
        <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
          {t("showcase.p2.header.policy")}
        </Text>
      </View>

      <Section
        id="highlights-dialog"
        title={t("showcase.p2.sections.highlights_dialog.title")}
        note={t("showcase.p2.sections.highlights_dialog.note")}
      >
        <HighlightsDialogDemo />
      </Section>
      <Section
        id="recovery-card"
        title={t("showcase.p2.sections.recovery_card.title")}
        note={t("showcase.p2.sections.recovery_card.note")}
      >
        <RecoveryCardDemo />
      </Section>
      <Section
        id="incoming-message-row"
        title={t("showcase.p2.sections.incoming_message_row.title")}
        note={t("showcase.p2.sections.incoming_message_row.note")}
      >
        <IncomingMessageRowDemo />
      </Section>
      <Section
        id="review-header"
        title={t("showcase.p2.sections.review_header.title")}
        note={t("showcase.p2.sections.review_header.note")}
      >
        <ReviewHeaderDemo />
      </Section>
      <Section
        id="session-fork-dialog"
        title={t("showcase.p2.sections.session_fork_dialog.title")}
        note={t("showcase.p2.sections.session_fork_dialog.note")}
      >
        <SessionForkDialogDemo />
      </Section>
      <Section
        id="worktree-badge"
        title={t("showcase.p2.sections.worktree_badge.title")}
        note={t("showcase.p2.sections.worktree_badge.note")}
      >
        <WorktreeBadgeDemo />
      </Section>
      <Section
        id="git-action-menu"
        title={t("showcase.p2.sections.git_action_menu.title")}
        note={t("showcase.p2.sections.git_action_menu.note")}
      >
        <GitActionMenuDemo />
      </Section>
      <Section
        id="commit-box"
        title={t("showcase.p2.sections.commit_box.title")}
        note={t("showcase.p2.sections.commit_box.note")}
      >
        <CommitBoxDemo />
      </Section>
      <Section
        id="tool-permissions-table"
        title={t("showcase.p2.sections.tool_permissions_table.title")}
        note={t("showcase.p2.sections.tool_permissions_table.note")}
      >
        <ToolPermissionsTableDemo />
      </Section>
    </View>
  );
}

import { Clipboard, effect, signal, Text, View } from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import {
  Badge,
  Button,
  DiffView,
  Input,
  PixelIcon,
  Popover,
  PopoverContent,
  PopoverTrigger,
  Spinner,
  type DiffLine,
  type DiffLineRange,
} from "nsh-glyph";
import type { AppModel } from "./app-model";
import { openInEditor } from "./editor";
import { createPullRequest } from "./git-pr";
import { patchQuote, patchQuoteSelection, type PatchSelectionQuote } from "./patch-review";
import {
  Divider,
  EmptyState,
  MenuPanel,
  MenuRow,
  WithTooltip,
} from "./ui-kit";
import type {
  GitBranchRow,
  GitCommitDetailRow,
  GitFileRow,
  GitLogEntryRow,
  GitStatusRow,
} from "./workspace-types";
import { formatBytes, parseActionResult, parseJson } from "./workspace-state";
import { runWorktreeSetup } from "./worktree-setup";

const COMMIT_CHUNK = 65_536;
type GitTab = "changes" | "history" | "branches" | "remotes" | "worktrees";

interface GitFilesResult {
  ok: boolean;
  files?: GitFileRow[];
  error?: string;
}

interface GitDiffResult {
  ok: boolean;
  patch?: string;
  cut?: boolean;
  error?: string;
}

interface GitLogResult {
  ok: boolean;
  entries?: GitLogEntryRow[];
  error?: string;
}

interface GitBranchesResult {
  ok: boolean;
  branches?: GitBranchRow[];
  error?: string;
}

interface GitRemotesResult {
  ok: boolean;
  remotes?: { name: string; url: string }[];
  error?: string;
}

function statusCode(file: GitFileRow): string {
  const code = `${file.index}${file.worktree}`.trim();
  if (file.untracked) {
    return "??";
  }
  return code || "M";
}

function commitMessageOf(result: { ok?: boolean; message?: string; error?: string }): string | null {
  return result.ok ? result.message ?? null : result.error ?? t("drawer.git.action_failed");
}

export function GitPanel(props: { model: AppModel; tick: () => number }) {
  const model = props.model;
  const tab = signal<GitTab>("changes");
  const loading = signal(false);
  const error = signal<string | null>(null);
  const files = signal<GitFileRow[]>([]);
  const chosen = signal<Record<string, boolean>>({});
  const selectedFile = signal<string | null>(null);
  const selectedStaged = signal(false);
  const diffText = signal("");
  const diffCut = signal(false);
  const diffLoading = signal(false);
  const diffError = signal<string | null>(null);
  const diffSelection = signal<DiffLineRange | null>(null);
  const diffSelectedLine = signal<number | null>(null);
  const commitMessage = signal("");
  const entries = signal<GitLogEntryRow[]>([]);
  const selectedCommit = signal<GitLogEntryRow | null>(null);
  const commitDetail = signal<GitCommitDetailRow | null>(null);
  const commitLoading = signal(false);
  const commitError = signal<string | null>(null);
  const branches = signal<GitBranchRow[]>([]);
  const remotes = signal<{ name: string; url: string }[]>([]);
  const localTick = signal(0);
  let lastKey = "";

  const snapshot = () => model.state();
  const cwd = () =>
    snapshot().cwd ||
    snapshot().currentProject.cwd ||
    snapshot().currentProject.root ||
    snapshot().git.root ||
    "";

  const loadDiff = (path: string, staged: boolean) => {
    if (!model.client.gitDiff) {
      diffError.set(t("drawer.git.diff_unavailable"));
      diffText.set("");
      return;
    }
    selectedFile.set(path);
    selectedStaged.set(staged);
    diffSelection.set(null);
    diffSelectedLine.set(null);
    diffLoading.set(true);
    diffError.set(null);
    const raw = model.client.gitDiff(cwd(), path, staged);
    const parsed = parseJson<GitDiffResult | null>(raw, null);
    diffLoading.set(false);
    if (!parsed || !parsed.ok) {
      diffText.set("");
      diffError.set(parsed?.error ?? t("drawer.git.diff_load_failed"));
      return;
    }
    diffText.set(parsed.patch ?? "");
    diffCut.set(parsed.cut ?? false);
  };

  const loadCommit = (revision: string, offset: number, append: boolean) => {
    if (!model.client.gitCommit) {
      commitError.set(t("drawer.git.commit_unavailable"));
      return;
    }
    commitLoading.set(true);
    commitError.set(null);
    const parsed = parseJson<GitCommitDetailRow | null>(
      model.client.gitCommit(cwd(), revision, offset, COMMIT_CHUNK),
      null,
    );
    commitLoading.set(false);
    if (!parsed || !parsed.ok) {
      commitError.set(parsed?.error ?? t("drawer.git.commit_read_failed"));
      if (!append) {
        commitDetail.set(null);
      }
      return;
    }
    if (append) {
      commitDetail.update((current) =>
        current
          ? {
              ...current,
              ...parsed,
              patch: current.patch + parsed.patch,
            }
          : parsed,
      );
    } else {
      commitDetail.set(parsed);
    }
  };

  const openCommit = (entry: GitLogEntryRow) => {
    selectedCommit.set(entry);
    commitDetail.set(null);
    loadCommit(entry.hash, 0, false);
  };

  const closeCommit = () => {
    selectedCommit.set(null);
    commitDetail.set(null);
    commitError.set(null);
    commitLoading.set(false);
  };

  const loadTab = (activeTab: GitTab, targetCwd: string) => {
    loading.set(true);
    error.set(null);
    if (activeTab === "changes") {
      if (!model.client.gitFiles) {
        loading.set(false);
        error.set(t("drawer.git.status_unavailable"));
        return;
      }
      const parsed = parseJson<GitFilesResult | null>(model.client.gitFiles(targetCwd), null);
      loading.set(false);
      if (!parsed || !parsed.ok) {
        files.set([]);
        error.set(parsed?.error ?? t("drawer.git.status_read_failed"));
        return;
      }
      const loaded = parsed.files ?? [];
      files.set(loaded);
      chosen.set({});
      const current = selectedFile();
      const keep = loaded.find((file) => file.path === current);
      const next = keep ?? loaded[0];
      if (next) {
        loadDiff(next.path, next.staged && !next.unstaged);
      } else {
        selectedFile.set(null);
        diffText.set("");
      }
      return;
    }
    if (activeTab === "history") {
      if (!model.client.gitLog) {
        loading.set(false);
        error.set(t("drawer.git.history_unavailable"));
        return;
      }
      const parsed = parseJson<GitLogResult | null>(model.client.gitLog(targetCwd, 40), null);
      loading.set(false);
      if (!parsed || !parsed.ok) {
        entries.set([]);
        error.set(parsed?.error ?? t("drawer.git.history_read_failed"));
        return;
      }
      entries.set(parsed.entries ?? []);
      selectedCommit.set(null);
      commitDetail.set(null);
      commitError.set(null);
      commitLoading.set(false);
      return;
    }
    if (activeTab === "branches") {
      if (!model.client.gitBranches) {
        loading.set(false);
        error.set(t("drawer.git.branches_unavailable"));
        return;
      }
      const parsed = parseJson<GitBranchesResult | null>(model.client.gitBranches(targetCwd), null);
      loading.set(false);
      if (!parsed || !parsed.ok) {
        branches.set([]);
        error.set(parsed?.error ?? t("drawer.git.branches_read_failed"));
        return;
      }
      branches.set(parsed.branches ?? []);
      return;
    }
    if (activeTab === "remotes") {
      if (!model.client.gitRemotes) {
        loading.set(false);
        error.set(t("drawer.git.remotes_unavailable"));
        return;
      }
      const parsed = parseJson<GitRemotesResult | null>(model.client.gitRemotes(targetCwd), null);
      loading.set(false);
      if (!parsed || !parsed.ok) {
        remotes.set([]);
        error.set(parsed?.error ?? t("drawer.git.remotes_read_failed"));
        return;
      }
      remotes.set(parsed.remotes ?? []);
      return;
    }
    loading.set(false);
  };

  effect(() => {
    const activeTab = tab();
    const tick = props.tick();
    const local = localTick();
    const targetCwd = cwd();
    const key = `${activeTab}:${targetCwd}:${tick}:${local}`;
    if (!targetCwd || key === lastKey) {
      return;
    }
    lastKey = key;
    if (!snapshot().git.isRepo) {
      loading.set(false);
      return;
    }
    loadTab(activeTab, targetCwd);
  });

  const showToastResult = (
    raw: string,
    fallback: string,
  ): boolean => {
    const result = parseActionResult(raw);
    const message = commitMessageOf(
      parseJson<{ ok?: boolean; message?: string; error?: string }>(raw, { ok: false }),
    );
    if (!result.ok) {
      model.toast(message ?? fallback, undefined, "danger");
      return false;
    }
    if (message) {
      model.toast(message);
    }
    model.refresh();
    localTick.update((value) => value + 1);
    return true;
  };

  const runAction = (action: "fetch" | "pull" | "push" | "stash" | "stash-pop") => {
    showToastResult(
      model.client.gitAction(cwd(), action),
      t("drawer.git.run_action_failed", { action }),
    );
  };

  const branchAction = (action: "switch" | "create" | "delete" | "merge", branch: string) => {
    if (!model.client.gitBranchAction) {
      model.toast(t("drawer.git.branch_actions_unavailable"), undefined, "danger");
      return;
    }
    showToastResult(
      model.client.gitBranchAction(cwd(), action, branch),
      t("drawer.git.branch_action_failed", { action, branch }),
    );
  };

  const stageSelected = () => {
    if (!model.client.stagePaths) {
      model.toast(t("drawer.git.staging_unavailable"), undefined, "danger");
      return;
    }
    const paths = Object.keys(chosen()).filter((path) => chosen()[path]);
    if (paths.length === 0) {
      model.toast(t("drawer.git.select_files_first"), undefined, "danger");
      return;
    }
    showToastResult(model.client.stagePaths(cwd(), paths), t("drawer.git.stage_failed"));
  };

  const unstageSelected = () => {
    const paths = Object.keys(chosen()).filter((path) => chosen()[path]);
    if (paths.length === 0) {
      model.toast(t("drawer.git.select_files_first"), undefined, "danger");
      return;
    }
    showToastResult(model.client.unstage(cwd(), paths), t("drawer.git.unstage_failed"));
  };

  const discardSelected = () => {
    const paths = Object.keys(chosen()).filter((path) => chosen()[path]);
    if (paths.length === 0) {
      model.toast(t("drawer.git.select_files_first"), undefined, "danger");
      return;
    }
    model.confirm({
      title: t("drawer.git.discard_confirm_title"),
      body: paths.join("\n"),
      confirmLabel: t("drawer.git.discard_confirm_label"),
      danger: true,
      onConfirm: () => {
        if (!model.client.discardPaths) {
          model.toast(t("drawer.git.discard_unavailable"), undefined, "danger");
          return;
        }
        showToastResult(
          model.client.discardPaths(cwd(), paths, true),
          t("drawer.git.discard_failed"),
        );
      },
    });
  };

  const commitStaged = () => {
    const message = commitMessage().trim();
    if (!message) {
      model.toast(t("drawer.git.commit_message_required"), undefined, "danger");
      return;
    }
    model.confirm({
      title: t("drawer.git.commit_confirm_title"),
      body: t("drawer.git.commit_confirm_body"),
      confirmLabel: t("drawer.git.commit_confirm_label"),
      onConfirm: () => {
        const success = showToastResult(
          model.client.commit(cwd(), message),
          t("drawer.git.commit_failed"),
        );
        if (success) {
          commitMessage.set("");
        }
      },
    });
  };

  const createBranch = () => {
    model.prompt({
      title: t("drawer.git.new_branch_title"),
      body: t("drawer.git.new_branch_body"),
      placeholder: "feat/my-change",
      confirmLabel: t("drawer.git.create_and_switch"),
      onConfirm: (value) => {
        const name = value.trim();
        if (name) {
          branchAction("create", name);
        }
      },
    });
  };

  const addRemote = () => {
    model.prompt({
      title: t("drawer.git.remote_name_title"),
      body: t("drawer.git.remote_name_body"),
      placeholder: "origin",
      confirmLabel: t("drawer.git.next"),
      onConfirm: (name) => {
        const remoteName = name.trim();
        if (!remoteName) {
          return;
        }
        model.prompt({
          title: t("drawer.git.remote_url_title"),
          body: t("drawer.git.remote_url_body"),
          placeholder: "https://github.com/owner/repo.git",
          confirmLabel: t("drawer.git.add_remote_confirm"),
          onConfirm: (url) => {
            const remoteUrl = url.trim();
            if (!remoteUrl || !model.client.gitRemoteAction) {
              return;
            }
            model.confirm({
              title: t("drawer.git.add_remote_confirm_title"),
              body: t("drawer.git.add_remote_confirm_body", {
                name: remoteName,
                url: remoteUrl,
              }),
              confirmLabel: t("drawer.git.add_remote_confirm"),
              onConfirm: () => {
                showToastResult(
                  model.client.gitRemoteAction!(
                    cwd(),
                    "add",
                    remoteName,
                    remoteUrl,
                  ),
                  t("drawer.git.add_remote_failed"),
                );
              },
            });
          },
        });
      },
    });
  };

  const newWorktree = () => {
    const source = snapshot().currentProject.cwd || cwd();
    model.prompt({
      title: t("drawer.git.new_worktree_title"),
      body: t("drawer.git.new_worktree_body"),
      placeholder: "feat/isolated-change",
      confirmLabel: t("drawer.git.create_worktree"),
      onConfirm: (value) => {
        const name = value.trim();
        if (!name) {
          return;
        }
        const raw = model.client.createWorktree(cwd(), name, null);
        const result = parseJson<{
          ok?: boolean;
          message?: string;
          error?: string;
          worktree?: { path?: string };
        }>(raw, { ok: false });
        if (!result.ok) {
          model.toast(result.error ?? t("drawer.git.create_worktree_failed"), undefined, "danger");
          return;
        }
        model.refresh();
        localTick.update((current) => current + 1);
        if (result.message) {
          model.toast(result.message);
        }
        const path = result.worktree?.path;
        if (path) {
          runWorktreeSetup(model, source, path);
        }
      },
    });
  };

  const selectedDiffQuote = (): PatchSelectionQuote | null => {
    const range = diffSelection();
    if (!range) {
      return null;
    }
    return patchQuoteSelection(diffText(), range.side, range.start, range.end);
  };

  const appendDiffFeedback = (target: string, quote: string, note: string) => {
    const header = t("drawer.changes.feedback.header", { target });
    const parts = [header];
    if (quote.trim().length > 0) {
      parts.push(`\`\`\`\n${quote}\n\`\`\``);
    }
    parts.push(note.trim());
    model.appendDraft(parts.join("\n"));
    model.toast(t("drawer.changes.feedback.toast_added"));
  };

  const promptDiffFeedback = (target: string, title: string, quote: string) => {
    model.prompt({
      title,
      body: t("drawer.changes.feedback.body"),
      placeholder: t("drawer.changes.feedback.placeholder"),
      confirmLabel: t("drawer.changes.feedback.confirm"),
      multiline: true,
      onConfirm: (note) => {
        if (note.trim().length > 0) {
          appendDiffFeedback(target, quote, note);
        }
      },
    });
  };

  const promptDiffQuote = (quote: PatchSelectionQuote) => {
    const path = selectedFile() ?? quote.path;
    if (quote.count > 1) {
      promptDiffFeedback(
        `${path}:${quote.start}-${quote.end}`,
        t("drawer.changes.feedback.title_lines", {
          path,
          start: quote.start,
          end: quote.end,
        }),
        quote.quote,
      );
      return;
    }
    promptDiffFeedback(
      `${path}:${quote.start}`,
      t("drawer.changes.feedback.title_line", { path, line: quote.start }),
      quote.quote,
    );
  };

  const onDiffSelectionChange = (range: DiffLineRange | null) => {
    diffSelection.set(range);
    if (!range) {
      return;
    }
    const quote = patchQuoteSelection(diffText(), range.side, range.start, range.end);
    if (quote) {
      diffSelectedLine.set(quote.end);
    }
  };

  const lineDiffFeedback = (line: DiffLine) => {
    const path = selectedFile() ?? "";
    if (!path) {
      return;
    }
    diffSelectedLine.set(line.number);
    const range = diffSelection();
    if (
      range &&
      range.side === line.side &&
      range.end > range.start &&
      line.line >= range.start &&
      line.line <= range.end
    ) {
      const quote = patchQuoteSelection(diffText(), range.side, range.start, range.end);
      if (quote) {
        promptDiffQuote(quote);
        return;
      }
    }
    const quote = patchQuote(diffText(), path, line.side, line.number);
    promptDiffFeedback(
      `${path}:${line.number}`,
      t("drawer.changes.feedback.title_line", { path, line: line.number }),
      quote,
    );
  };

  const openDiffEditor = async (line: number | null) => {
    const path = selectedFile();
    if (!path) {
      return;
    }
    const result = await openInEditor(model, path, line);
    if (!result.ok) {
      model.toast(result.error ?? t("drawer.changes.editor_failed"), undefined, "danger");
    }
  };

  const openWorktree = (worktree: { path: string }) => {
    const source = snapshot().currentProject.cwd || cwd();
    const result = parseActionResult(model.client.addProject(worktree.path));
    if (!result.ok) {
      model.toast(result.error ?? t("drawer.git.open_project_failed"), undefined, "danger");
      return;
    }
    model.refresh();
    model.client.newChat(result.cwd ?? worktree.path);
    model.refresh();
    runWorktreeSetup(model, source, worktree.path);
  };

  const repo = (): GitStatusRow => snapshot().git;
  const syncText = () => {
    const git = repo();
    if (git.ahead > 0 || git.behind > 0) {
      return `↑${git.ahead} ↓${git.behind}`;
    }
    return git.upstream ? t("drawer.git.up_to_date") : t("drawer.git.no_upstream");
  };

  const activeChosen = () => Object.values(chosen()).some(Boolean);
  const tabs: { id: GitTab; labelKey: TranslationKey; icon: string }[] = [
    { id: "changes", labelKey: "drawer.common.tab_changes", icon: "git-commit" },
    { id: "history", labelKey: "drawer.git.tab_history", icon: "clock" },
    { id: "branches", labelKey: "drawer.git.tab_branches", icon: "git-branch" },
    { id: "remotes", labelKey: "drawer.git.tab_remotes", icon: "globe" },
    { id: "worktrees", labelKey: "drawer.git.tab_worktrees", icon: "git-merge" },
  ];

  return (
    <If
      when={repo().isRepo}
      else={
        <EmptyState
          icon="git-branch"
          title={t("drawer.git.no_repo_title")}
          description={repo().reason ?? t("drawer.git.no_repo_description")}
        />
      }
    >
    <View testID="git-panel" class="flex w-full min-w-0 flex-col gap-2">
      <View class="flex w-full min-w-0 flex-row items-center gap-2">
        <PixelIcon name="git-branch" size="sm" tone="muted" />
        <Text class="min-w-0 truncate font-mono text-meta font-bold text-foreground">
          {repo().branch ?? t("drawer.git.detached_head")}
        </Text>
        <Text class="shrink-0 font-mono text-meta text-muted-foreground">
          {syncText()}
        </Text>
        <View class="flex-1" />
        <Popover placement="bottom" align="end">
          <WithTooltip label={t("drawer.git.git_actions")} placement="bottom" align="end">
            <PopoverTrigger
              label={null}
              accessibilityLabel={t("drawer.git.git_actions")}
              class="flex h-7 w-7 items-center justify-center hover:bg-secondary"
            >
              <PixelIcon name="more-horizontal" size="xs" tone="muted" />
            </PopoverTrigger>
          </WithTooltip>
          <PopoverContent contentClass="min-w-53 p-0">
            <MenuPanel>
              <MenuRow label={t("drawer.git.fetch")} icon="refresh" onPress={() => runAction("fetch")} />
              <MenuRow label={t("drawer.git.pull_fast_forward")} icon="arrow-down" onPress={() => runAction("pull")} />
              <MenuRow label={t("drawer.git.push")} icon="arrow-up" onPress={() => runAction("push")} />
              <MenuRow
                label={t("drawer.git.stash_untracked")}
                icon="archive"
                onPress={() => runAction("stash")}
              />
              <MenuRow
                label={t("drawer.git.pop_stash")}
                icon="undo"
                onPress={() => runAction("stash-pop")}
              />
              <Divider />
              <MenuRow
                label={t("drawer.git.create_pr")}
                icon="git-branch"
                onPress={() => createPullRequest(model, cwd())}
              />
              <MenuRow
                label={t("drawer.git.undo_last_commit")}
                icon="undo"
                disabled={!snapshot().commit.canUndo}
                hint={snapshot().commit.undoReason ?? ""}
                onPress={() =>
                  showToastResult(model.client.undoCommit(cwd()), t("drawer.git.undo_failed"))
                }
              />
            </MenuPanel>
          </PopoverContent>
        </Popover>
      </View>

      <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-1 border-b border-border">
        {tabs.map((item) => (
          <View
            role="button"
            focusable
            accessibilityLabel={t("drawer.git.tab_a11y", { tab: t(item.labelKey) })}
            onPress={() => {
              tab.set(item.id);
              error.set(null);
            }}
            class={`flex cursor-pointer items-center gap-1 border-b-2 p-2 font-mono text-meta ${
              tab() === item.id
                ? "border-b-primary font-bold text-foreground"
                : "border-b-transparent text-muted-foreground hover:text-foreground"
            }`}
          >
            <PixelIcon
              name={item.icon}
              size="xs"
              tone={tab() === item.id ? "primary" : "muted"}
            />
            <Text class="font-mono text-meta">{t(item.labelKey)}</Text>
          </View>
        ))}
      </View>

      <If when={loading()}>
        <View class="flex flex-row items-center gap-2">
          <Spinner variant="matrix" size="sm" accessibilityLabel={t("drawer.git.loading_panel")} />
          <Text class="font-mono text-meta text-muted-foreground">{t("drawer.git.loading")}</Text>
        </View>
      </If>
      <If when={error() !== null}>
        <View class="flex flex-col gap-1 border border-destructive bg-background p-2">
          <Text class="font-mono text-meta text-destructive">{error() ?? ""}</Text>
          <Button
            label={t("drawer.common.try_again")}
            icon="refresh"
            variant="outline"
            size="xs"
            onPress={() => {
              lastKey = "";
              localTick.update((value) => value + 1);
            }}
          />
        </View>
      </If>

      <If when={tab() === "changes"}>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <If when={files().length === 0 && !loading() && error() === null}>
            <EmptyState
              icon="check"
              title={t("drawer.git.nothing_to_commit")}
              description={t("drawer.git.working_tree_clean")}
            />
          </If>
          <If when={files().length > 0}>
            <View class="flex w-full min-w-0 flex-col border border-border bg-background">
              {files().map((file) => {
                const checked = chosen()[file.path] === true;
                const active = selectedFile() === file.path;
                return (
                  <View
                    class={`flex w-full min-w-0 flex-row items-center gap-1 border-b border-border last:border-b-0 ${
                      active ? "bg-secondary" : ""
                    }`}
                  >
                    <View
                      role="checkbox"
                      focusable
                      accessibilityLabel={t("drawer.git.select_file_a11y", { path: file.path })}
                      onPress={() =>
                        chosen.update((current) => ({
                          ...current,
                          [file.path]: !checked,
                        }))
                      }
                      class="flex h-8 w-7 shrink-0 cursor-pointer items-center justify-center hover:bg-secondary"
                    >
                      <Text class="font-mono text-meta text-foreground">
                        {checked ? "[x]" : "[ ]"}
                      </Text>
                    </View>
                    <View
                      role="button"
                      focusable
                      accessibilityLabel={t("drawer.git.inspect_file_a11y", { path: file.path })}
                      onPress={() => loadDiff(file.path, file.staged && !file.unstaged)}
                      class="flex min-h-8 min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 p-1 hover:bg-secondary"
                    >
                      <Text class="w-6 shrink-0 font-mono text-meta font-bold text-accent-foreground">
                        {statusCode(file)}
                      </Text>
                      <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                        {file.path}
                      </Text>
                      <If when={file.staged}>
                        <Badge label={t("drawer.git.badge_staged")} variant="secondary" />
                      </If>
                      <If when={file.unstaged || file.untracked}>
                        <Badge label={t("drawer.git.badge_working")} variant="outline" />
                      </If>
                      <If when={!file.binary}>
                        <Text class="shrink-0 font-mono text-meta text-accent-foreground">{`+${file.added}`}</Text>
                        <Text class="shrink-0 font-mono text-meta text-destructive">{`−${file.removed}`}</Text>
                      </If>
                    </View>
                  </View>
                );
              })}
            </View>
            <If when={activeChosen()}>
              <View class="flex w-full flex-row flex-wrap items-center gap-2 border border-border bg-secondary p-2">
                <Button label={t("drawer.git.stage_selected")} icon="plus" variant="outline" size="xs" onPress={stageSelected} />
                <Button label={t("drawer.git.unstage")} icon="minus" variant="outline" size="xs" onPress={unstageSelected} />
                <Button label={t("drawer.git.discard_unstaged")} icon="trash" variant="destructive" size="xs" onPress={discardSelected} />
              </View>
            </If>
            <View class="flex w-full flex-col gap-1">
              <Text class="font-mono text-meta font-bold text-muted-foreground">
                {t("drawer.git.commit_message_heading")}
              </Text>
              <Input
                value={commitMessage()}
                placeholder={t("drawer.git.commit_message_placeholder")}
                accessibilityLabel={t("drawer.git.commit_message_placeholder")}
                autoCorrect={false}
                submitBehavior="submit"
                class="h-8 w-full"
                onChange={(event) => commitMessage.set(event.value)}
                onSubmit={commitStaged}
              />
              <View class="flex flex-row items-center gap-2">
                <Button
                  label={t("drawer.git.commit_staged")}
                  icon="git-commit"
                  variant="default"
                  size="sm"
                  disabled={
                    commitMessage().trim().length === 0 ||
                    !snapshot().commit.canCommit
                  }
                  onPress={commitStaged}
                />
                <Text class="font-mono text-meta text-muted-foreground">
                  {snapshot().commit.commitReason ?? t("drawer.git.staged_count", { count: snapshot().commit.stagedCount })}
                </Text>
              </View>
            </View>
            <If when={files().some((file) => `${file.index}${file.worktree}`.includes("U"))}>
              <Text class="font-mono text-meta text-destructive">
                {t("drawer.git.resolve_conflicts")}
              </Text>
            </If>
            <If when={selectedFile() !== null}>
              <View class="flex w-full flex-col gap-1 border-t border-border pt-2">
                <View class="flex w-full flex-row items-center gap-2">
                  <Text class="font-mono text-meta font-bold text-muted-foreground">
                    {selectedStaged() ? t("drawer.git.staged_heading") : t("drawer.git.working_tree_heading")}
                  </Text>
                  <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                    {selectedFile() ?? ""}
                  </Text>
                  <Button
                    label={t("drawer.common.tab_preview")}
                    icon="eye"
                    variant="ghost"
                    size="xs"
                    onPress={() =>
                      model.openDrawer("files", {
                        root: "work",
                        path: selectedFile() ?? "",
                        name: (selectedFile() ?? "").split("/").pop() ?? "",
                      })
                    }
                  />
                  <Button
                    label={t("drawer.changes.action.comment")}
                    icon="pencil"
                    variant="ghost"
                    size="xs"
                    accessibilityLabel={t("drawer.changes.comment_accessibility", {
                      path: selectedFile() ?? "",
                    })}
                    onPress={() =>
                      promptDiffFeedback(
                        selectedFile() ?? "",
                        t("drawer.changes.feedback.title_file", {
                          path: selectedFile() ?? "",
                        }),
                        "",
                      )
                    }
                  />
                  <Button
                    label={t("drawer.changes.action.editor")}
                    icon="code"
                    variant="ghost"
                    size="xs"
                    accessibilityLabel={t("drawer.changes.editor_accessibility", {
                      path: selectedFile() ?? "",
                    })}
                    onPress={() => void openDiffEditor(diffSelectedLine())}
                  />
                </View>
                <If when={diffSelection() !== null && selectedDiffQuote() !== null}>
                  <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border border-border bg-secondary px-2 py-1">
                    <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                      {selectedFile() ?? selectedDiffQuote()?.path ?? ""}
                      {selectedDiffQuote()?.start === selectedDiffQuote()?.end
                        ? `:${selectedDiffQuote()?.start ?? 0}`
                        : `:${selectedDiffQuote()?.start ?? 0}-${selectedDiffQuote()?.end ?? 0}`}
                    </Text>
                    <Button
                      label={t("drawer.changes.action.comment_selection", {
                        count: selectedDiffQuote()?.count ?? 0,
                      })}
                      icon="pencil"
                      variant="outline"
                      size="xs"
                      onPress={() => {
                        const quote = selectedDiffQuote();
                        if (quote) {
                          promptDiffQuote(quote);
                        }
                      }}
                    />
                    <Button
                      label={t("drawer.changes.action.editor")}
                      icon="code"
                      variant="outline"
                      size="xs"
                      onPress={() => void openDiffEditor(selectedDiffQuote()?.end ?? null)}
                    />
                  </View>
                </If>
                <If when={diffError() !== null}>
                  <Text class="font-mono text-meta text-destructive">{diffError() ?? ""}</Text>
                </If>
                <If when={diffText().length > 0}>
                  <DiffView
                    patch={diffText()}
                    layout="unified"
                    inline="word"
                    indicators="classic"
                    contextLines={3}
                    maxHeight={300}
                    selectLineOnPress
                    onLineNumberPress={(event) => lineDiffFeedback(event.line)}
                    onLineSelectionChange={(event) => onDiffSelectionChange(event.range)}
                    class="w-full"
                  />
                </If>
                <If when={diffText().length === 0 && diffError() === null && !diffLoading()}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("drawer.git.no_text_diff")}
                  </Text>
                </If>
                <If when={diffCut()}>
                  <Text class="font-mono text-meta text-muted-foreground">{t("drawer.git.diff_truncated")}</Text>
                </If>
              </View>
            </If>
          </If>
        </View>
      </If>

      <If when={tab() === "history"}>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <If when={selectedCommit() === null}>
            <If when={entries().length === 0 && !loading() && error() === null}>
              <EmptyState
                icon="clock"
                title={t("drawer.git.no_commits_title")}
                description={t("drawer.git.no_commits_description")}
              />
            </If>
            <View class="flex w-full min-w-0 flex-col border border-border bg-background">
              {entries().map((entry) => (
                <View
                  role="button"
                  focusable
                  accessibilityLabel={t("drawer.git.commit_a11y", { hash: entry.shortHash, subject: entry.subject })}
                  onPress={() => openCommit(entry)}
                  class="flex min-h-8 w-full min-w-0 cursor-pointer flex-col gap-1 border-b border-border p-2 last:border-b-0 hover:bg-secondary"
                >
                  <View class="flex w-full min-w-0 flex-row items-center gap-2">
                    <Text class="shrink-0 font-mono text-meta font-bold text-accent-foreground">
                      {entry.shortHash}
                    </Text>
                    <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                      {entry.subject}
                    </Text>
                  </View>
                  <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                    {`${entry.author} · ${entry.date}`}
                  </Text>
                </View>
              ))}
            </View>
          </If>
          <If when={selectedCommit() !== null}>
            <View testID="commit-detail" class="flex w-full min-w-0 flex-col gap-2">
              <View class="flex w-full flex-row flex-wrap items-center gap-2">
                <Button
                  label={t("drawer.git.back_to_history")}
                  icon="arrow-left"
                  variant="outline"
                  size="xs"
                  onPress={closeCommit}
                />
                <View class="flex-1" />
                <Button
                  label={t("drawer.git.copy_hash")}
                  icon="copy"
                  variant="ghost"
                  size="xs"
                  onPress={() => {
                    const hash = selectedCommit()?.hash ?? commitDetail()?.hash ?? "";
                    if (!hash) {
                      return;
                    }
                    Promise.resolve(Clipboard.writeText(hash))
                      .then((result) => {
                        if (result === "failed") {
                          model.toast(t("drawer.git.copy_hash_failed"), undefined, "danger");
                        } else {
                          model.toast(
                            t("drawer.git.copied_commit_hash", {
                              hash: selectedCommit()?.shortHash ?? hash.slice(0, 7),
                            }),
                          );
                        }
                      })
                      .catch(() =>
                        model.toast(t("drawer.git.copy_hash_failed"), undefined, "danger"),
                      );
                  }}
                />
              </View>
              <View class="flex w-full flex-col gap-1 border border-border bg-card p-2">
                <Text class="font-mono text-meta font-bold text-foreground">
                  {commitDetail()?.subject ?? selectedCommit()?.subject ?? ""}
                </Text>
                <Text class="font-mono text-meta text-muted-foreground">
                  {`${commitDetail()?.hash ?? selectedCommit()?.hash ?? ""} · ${
                    commitDetail()?.author ?? selectedCommit()?.author ?? ""
                  } · ${commitDetail()?.date ?? selectedCommit()?.date ?? ""}`}
                </Text>
              </View>
              <If when={commitLoading() && commitDetail() === null}>
                <View class="flex flex-row items-center gap-2">
                  <Spinner
                    variant="matrix"
                    size="sm"
                    accessibilityLabel={t("drawer.git.loading_panel")}
                  />
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("drawer.git.loading")}
                  </Text>
                </View>
              </If>
              <If when={commitError() !== null}>
                <View class="flex flex-col gap-1 border border-destructive bg-background p-2">
                  <Text class="font-mono text-meta text-destructive">
                    {commitError() ?? ""}
                  </Text>
                  <Button
                    label={t("drawer.common.try_again")}
                    icon="refresh"
                    variant="outline"
                    size="xs"
                    onPress={() => {
                      const entry = selectedCommit();
                      if (entry) {
                        loadCommit(entry.hash, 0, false);
                      }
                    }}
                  />
                </View>
              </If>
              <If when={commitDetail() !== null}>
                <If when={(commitDetail()?.files.length ?? 0) > 0}>
                  <View class="flex w-full min-w-0 flex-col border border-border bg-background">
                    {commitDetail()?.files.map((file) => (
                      <View class="flex min-h-8 w-full min-w-0 flex-row items-center gap-2 border-b border-border px-2 py-1 last:border-b-0">
                        <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                          {file.path}
                        </Text>
                        <If when={file.binary}>
                          <Badge label={t("drawer.git.binary")} variant="secondary" />
                        </If>
                        <If when={!file.binary}>
                          <Text class="shrink-0 font-mono text-meta text-accent-foreground">
                            {`+${file.added}`}
                          </Text>
                          <Text class="shrink-0 font-mono text-meta text-destructive">
                            {`−${file.removed}`}
                          </Text>
                        </If>
                      </View>
                    ))}
                  </View>
                </If>
                <If when={(commitDetail()?.patch.length ?? 0) > 0}>
                  <DiffView
                    patch={commitDetail()?.patch ?? ""}
                    layout="unified"
                    inline="word"
                    indicators="classic"
                    contextLines={3}
                    maxHeight={320}
                    class="w-full"
                  />
                </If>
                <If when={!commitLoading() && (commitDetail()?.patch.length ?? 0) === 0}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("drawer.git.no_text_diff")}
                  </Text>
                </If>
                <View class="flex w-full flex-row flex-wrap items-center gap-2">
                  <If when={commitDetail() !== null && commitDetail()?.eof === false}>
                    <Button
                      label={t("drawer.git.load_more")}
                      icon="chevron-down"
                      variant="outline"
                      size="xs"
                      onPress={() => {
                        const entry = selectedCommit();
                        const detail = commitDetail();
                        if (entry && detail) {
                          loadCommit(entry.hash, detail.nextOffset, true);
                        }
                      }}
                    />
                  </If>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {t("drawer.git.commit_patch_size", {
                      size: formatBytes(
                        commitDetail()?.size ?? commitDetail()?.patch.length ?? 0,
                      ),
                    })}
                  </Text>
                </View>
              </If>
            </View>
          </If>
        </View>
      </If>

      <If when={tab() === "branches"}>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <Button label={t("drawer.git.create_switch_branch")} icon="git-branch" variant="outline" size="xs" onPress={createBranch} />
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {branches().map((branch) => (
              <View class="flex min-h-9 w-full min-w-0 flex-row items-center gap-2 border-b border-border p-2 last:border-b-0">
                <Text class="min-w-0 flex-1 truncate font-mono text-meta text-foreground">
                  {branch.name}
                </Text>
                <If when={branch.current}>
                  <Badge label={t("drawer.git.current")} variant="accent" />
                </If>
                <If when={!branch.current}>
                  <Button
                    label={t("drawer.git.switch")}
                    icon="git-branch"
                    variant="outline"
                    size="xs"
                    onPress={() => branchAction("switch", branch.name)}
                  />
                </If>
                <If when={!branch.current}>
                  <Button
                    label={t("drawer.git.merge")}
                    icon="git-merge"
                    variant="ghost"
                    size="xs"
                    onPress={() =>
                      model.confirm({
                        title: t("drawer.git.merge_confirm_title"),
                        body: t("drawer.git.merge_confirm_body", {
                          branch: branch.name,
                          target: repo().branch ?? t("drawer.git.current_branch"),
                        }),
                        confirmLabel: t("drawer.git.merge_confirm_label"),
                        onConfirm: () => branchAction("merge", branch.name),
                      })
                    }
                  />
                </If>
                <If when={!branch.current && branch.merged}>
                  <Button
                    label={t("drawer.git.delete")}
                    icon="trash"
                    variant="ghost"
                    size="xs"
                    onPress={() =>
                      model.confirm({
                        title: t("drawer.git.delete_confirm_title"),
                        body: t("drawer.git.delete_confirm_body", { branch: branch.name }),
                        confirmLabel: t("drawer.git.delete_confirm_label"),
                        danger: true,
                        onConfirm: () => branchAction("delete", branch.name),
                      })
                    }
                  />
                </If>
              </View>
            ))}
          </View>
        </View>
      </If>

      <If when={tab() === "remotes"}>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <Text class="font-mono text-meta text-muted-foreground">
            {t("drawer.git.remotes_note")}
          </Text>
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {remotes().map((remote) => (
              <View class="flex min-h-9 w-full min-w-0 flex-row items-center gap-2 border-b border-border p-2 last:border-b-0">
                <Text class="shrink-0 font-mono text-meta font-bold text-foreground">
                  {remote.name}
                </Text>
                <Text class="min-w-0 flex-1 truncate font-mono text-meta text-muted-foreground">
                  {remote.url}
                </Text>
                <Button
                  label={t("drawer.git.remove")}
                  icon="trash"
                  variant="destructive"
                  size="xs"
                  onPress={() =>
                    model.confirm({
                      title: t("drawer.git.remove_remote_title"),
                      body: t("drawer.git.remove_remote_body", { name: remote.name }),
                      confirmLabel: t("drawer.git.remove_confirm_label"),
                      danger: true,
                      onConfirm: () => {
                        if (model.client.gitRemoteAction) {
                          showToastResult(
                            model.client.gitRemoteAction(cwd(), "remove", remote.name, null),
                            t("drawer.git.remove_remote_failed"),
                          );
                        }
                      },
                    })
                  }
                />
              </View>
            ))}
          </View>
          <Button label={t("drawer.git.add_remote")} icon="plus" variant="outline" size="xs" onPress={addRemote} />
        </View>
      </If>

      <If when={tab() === "worktrees"}>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <Text class="font-mono text-body leading-relaxed text-muted-foreground">
            {t("drawer.git.worktrees_note")}
          </Text>
          <If when={snapshot().worktrees.worktrees.length === 0}>
            <EmptyState
              icon="git-merge"
              title={t("drawer.git.no_worktrees_title")}
              description={snapshot().worktrees.reason ?? t("drawer.git.no_worktrees_description")}
            />
          </If>
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {snapshot().worktrees.worktrees.map((worktree) => (
              <View class="flex min-h-9 w-full min-w-0 flex-col gap-1 border-b border-border p-2 last:border-b-0">
                <View class="flex w-full min-w-0 flex-row items-center gap-2">
                  <Text class="min-w-0 flex-1 truncate font-mono text-meta font-bold text-foreground">
                    {worktree.branch ?? t("drawer.git.detached_head")}
                  </Text>
                  <If when={worktree.isCurrent}>
                    <Badge label={t("drawer.git.current")} variant="accent" />
                  </If>
                </View>
                <Text class="min-w-0 truncate font-mono text-meta text-muted-foreground">
                  {worktree.path}
                </Text>
                <View class="flex flex-row flex-wrap items-center gap-2">
                  <Button
                    label={t("drawer.git.open_project")}
                    icon="folder"
                    variant="outline"
                    size="xs"
                    onPress={() => openWorktree(worktree)}
                  />
                  <If when={!worktree.isMain}>
                    <Button
                      label={t("drawer.git.merge_worktree")}
                      icon="git-merge"
                      variant="outline"
                      size="xs"
                      disabled={!worktree.canMerge}
                      onPress={() =>
                        model.confirm({
                          title: t("drawer.git.merge_worktree_title"),
                          body: t("drawer.git.merge_worktree_body", {
                            branch: worktree.branch ?? worktree.path,
                            path: worktree.path,
                          }),
                          confirmLabel: t("drawer.git.merge_confirm_label"),
                          onConfirm: () =>
                            showToastResult(
                              model.client.mergeWorktree(cwd(), worktree.path),
                              t("drawer.git.merge_worktree_failed"),
                            ),
                        })
                      }
                    />
                  </If>
                  <Button
                    label={t("drawer.git.remove")}
                    icon="trash"
                    variant="destructive"
                    size="xs"
                    disabled={!worktree.canRemove}
                    onPress={() =>
                      model.confirm({
                        title: t("drawer.git.remove_worktree_title"),
                        body: t("drawer.git.remove_worktree_body", { path: worktree.path }),
                        confirmLabel: t("drawer.git.remove_confirm_label"),
                        danger: true,
                        onConfirm: () =>
                          showToastResult(
                            model.client.removeWorktree(cwd(), worktree.path),
                            t("drawer.git.remove_worktree_failed"),
                          ),
                      })
                    }
                  />
                </View>
                <If when={worktree.mergeReason && !worktree.canMerge}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {worktree.mergeReason}
                  </Text>
                </If>
                <If when={worktree.removeReason && !worktree.canRemove}>
                  <Text class="font-mono text-meta text-muted-foreground">
                    {worktree.removeReason}
                  </Text>
                </If>
              </View>
            ))}
          </View>
          <Button label={t("drawer.git.new_isolated_worktree")} icon="git-merge" variant="outline" size="xs" onPress={newWorktree} />
        </View>
      </If>
    </View>
    </If>
  );
}

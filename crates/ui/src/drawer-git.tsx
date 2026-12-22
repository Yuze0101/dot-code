import { Clipboard, effect, signal, Text, View } from "nsh";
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
} from "nsh-glyph";
import type { AppModel } from "./app-model";
import {
  Divider,
  EmptyState,
  MenuPanel,
  MenuRow,
  WithTooltip,
} from "./ui-kit";
import type {
  GitBranchRow,
  GitFileRow,
  GitLogEntryRow,
  GitStatusRow,
} from "./workspace-types";
import { parseActionResult, parseJson } from "./workspace-state";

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
  return result.ok ? result.message ?? null : result.error ?? "Git action failed.";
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
  const commitMessage = signal("");
  const entries = signal<GitLogEntryRow[]>([]);
  const selectedCommit = signal<GitLogEntryRow | null>(null);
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
      diffError.set("Git diff is not available in this host build.");
      diffText.set("");
      return;
    }
    selectedFile.set(path);
    selectedStaged.set(staged);
    diffLoading.set(true);
    diffError.set(null);
    const raw = model.client.gitDiff(cwd(), path, staged);
    const parsed = parseJson<GitDiffResult | null>(raw, null);
    diffLoading.set(false);
    if (!parsed || !parsed.ok) {
      diffText.set("");
      diffError.set(parsed?.error ?? "Could not load this diff.");
      return;
    }
    diffText.set(parsed.patch ?? "");
    diffCut.set(parsed.cut ?? false);
  };

  const loadTab = (activeTab: GitTab, targetCwd: string) => {
    loading.set(true);
    error.set(null);
    if (activeTab === "changes") {
      if (!model.client.gitFiles) {
        loading.set(false);
        error.set("Git status is not available in this host build.");
        return;
      }
      const parsed = parseJson<GitFilesResult | null>(model.client.gitFiles(targetCwd), null);
      loading.set(false);
      if (!parsed || !parsed.ok) {
        files.set([]);
        error.set(parsed?.error ?? "Could not read Git status.");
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
        error.set("Git history is not available in this host build.");
        return;
      }
      const parsed = parseJson<GitLogResult | null>(model.client.gitLog(targetCwd, 40), null);
      loading.set(false);
      if (!parsed || !parsed.ok) {
        entries.set([]);
        error.set(parsed?.error ?? "Could not read Git history.");
        return;
      }
      entries.set(parsed.entries ?? []);
      selectedCommit.set(parsed.entries?.[0] ?? null);
      return;
    }
    if (activeTab === "branches") {
      if (!model.client.gitBranches) {
        loading.set(false);
        error.set("Git branches are not available in this host build.");
        return;
      }
      const parsed = parseJson<GitBranchesResult | null>(model.client.gitBranches(targetCwd), null);
      loading.set(false);
      if (!parsed || !parsed.ok) {
        branches.set([]);
        error.set(parsed?.error ?? "Could not read Git branches.");
        return;
      }
      branches.set(parsed.branches ?? []);
      return;
    }
    if (activeTab === "remotes") {
      if (!model.client.gitRemotes) {
        loading.set(false);
        error.set("Git remotes are not available in this host build.");
        return;
      }
      const parsed = parseJson<GitRemotesResult | null>(model.client.gitRemotes(targetCwd), null);
      loading.set(false);
      if (!parsed || !parsed.ok) {
        remotes.set([]);
        error.set(parsed?.error ?? "Could not read Git remotes.");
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
    showToastResult(model.client.gitAction(cwd(), action), `Could not run Git ${action}.`);
  };

  const branchAction = (action: "switch" | "create" | "delete" | "merge", branch: string) => {
    if (!model.client.gitBranchAction) {
      model.toast("Git branch operations are not available in this host build.", undefined, "danger");
      return;
    }
    showToastResult(
      model.client.gitBranchAction(cwd(), action, branch),
      `Could not ${action} branch ${branch}.`,
    );
  };

  const stageSelected = () => {
    if (!model.client.stagePaths) {
      model.toast("Staging files is not available in this host build.", undefined, "danger");
      return;
    }
    const paths = Object.keys(chosen()).filter((path) => chosen()[path]);
    if (paths.length === 0) {
      model.toast("Select files first.", undefined, "danger");
      return;
    }
    showToastResult(model.client.stagePaths(cwd(), paths), "Could not stage the selected files.");
  };

  const unstageSelected = () => {
    const paths = Object.keys(chosen()).filter((path) => chosen()[path]);
    if (paths.length === 0) {
      model.toast("Select files first.", undefined, "danger");
      return;
    }
    showToastResult(model.client.unstage(cwd(), paths), "Could not unstage the selected files.");
  };

  const discardSelected = () => {
    const paths = Object.keys(chosen()).filter((path) => chosen()[path]);
    if (paths.length === 0) {
      model.toast("Select files first.", undefined, "danger");
      return;
    }
    model.confirm({
      title: "Discard unstaged changes?",
      body: paths.join("\n"),
      confirmLabel: "Discard",
      danger: true,
      onConfirm: () => {
        if (!model.client.discardPaths) {
          model.toast("Discarding changes is not available in this host build.", undefined, "danger");
          return;
        }
        showToastResult(
          model.client.discardPaths(cwd(), paths, true),
          "Could not discard the selected changes.",
        );
      },
    });
  };

  const commitStaged = () => {
    const message = commitMessage().trim();
    if (!message) {
      model.toast("Write a commit message first.", undefined, "danger");
      return;
    }
    model.confirm({
      title: "Commit staged files?",
      body: "Git hooks and signing run as configured. Only the index is committed.",
      confirmLabel: "Commit",
      onConfirm: () => {
        const success = showToastResult(
          model.client.commit(cwd(), message),
          "Could not commit the staged files.",
        );
        if (success) {
          commitMessage.set("");
        }
      },
    });
  };

  const createBranch = () => {
    model.prompt({
      title: "New branch",
      body: "Branch name. Uncommitted changes carry over.",
      placeholder: "feat/my-change",
      confirmLabel: "Create & switch",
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
      title: "Remote name",
      body: "For example: origin",
      placeholder: "origin",
      confirmLabel: "Next",
      onConfirm: (name) => {
        const remoteName = name.trim();
        if (!remoteName) {
          return;
        }
        model.prompt({
          title: "Remote URL",
          body: "HTTPS or git@host:repository; no embedded passwords.",
          placeholder: "https://github.com/owner/repo.git",
          confirmLabel: "Add remote",
          onConfirm: (url) => {
            if (!url.trim() || !model.client.gitRemoteAction) {
              return;
            }
            showToastResult(
              model.client.gitRemoteAction(cwd(), "add", remoteName, url.trim()),
              "Could not add this remote.",
            );
          },
        });
      },
    });
  };

  const newWorktree = () => {
    model.prompt({
      title: "New isolated worktree",
      body: "New branch name. A worktree folder is created beside the repository.",
      placeholder: "feat/isolated-change",
      confirmLabel: "Create worktree",
      onConfirm: (value) => {
        const name = value.trim();
        if (!name) {
          return;
        }
        showToastResult(
          model.client.createWorktree(cwd(), name, null),
          "Could not create this worktree.",
        );
      },
    });
  };

  const repo = (): GitStatusRow => snapshot().git;
  const syncText = () => {
    const git = repo();
    if (git.ahead > 0 || git.behind > 0) {
      return `↑${git.ahead} ↓${git.behind}`;
    }
    return git.upstream ? "Up to date" : "No upstream";
  };

  const activeChosen = () => Object.values(chosen()).some(Boolean);
  const tabs: { id: GitTab; label: string }[] = [
    { id: "changes", label: "Changes" },
    { id: "history", label: "History" },
    { id: "branches", label: "Branches" },
    { id: "remotes", label: "Remotes" },
    { id: "worktrees", label: "Worktrees" },
  ];

  return (
    <If
      when={repo().isRepo}
      else={
        <EmptyState
          icon="git-branch"
          title="No Git repository"
          description={repo().reason ?? "This project is not a Git repository. Git actions are unavailable here."}
        />
      }
    >
    <View testID="git-panel" class="flex w-full min-w-0 flex-col gap-2">
      <View class="flex w-full min-w-0 flex-row items-center gap-1.5">
        <PixelIcon name="git-branch" size="sm" tone="muted" />
        <Text class="min-w-0 truncate font-mono text-xs font-bold text-foreground">
          {repo().branch ?? "Detached HEAD"}
        </Text>
        <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
          {syncText()}
        </Text>
        <View class="flex-1" />
        <Popover placement="bottom" align="end">
          <WithTooltip label="Git actions" placement="bottom" align="end">
            <PopoverTrigger
              label={null}
              accessibilityLabel="Git actions"
              class="flex h-7 w-7 items-center justify-center hover:bg-secondary"
            >
              <PixelIcon name="more-horizontal" size="xs" tone="muted" />
            </PopoverTrigger>
          </WithTooltip>
          <PopoverContent contentClass="min-w-[210px] p-0">
            <MenuPanel>
              <MenuRow label="Fetch" icon="refresh" disabled={snapshot().busy} onPress={() => runAction("fetch")} />
              <MenuRow label="Pull (fast-forward only)" icon="arrow-down" disabled={snapshot().busy} onPress={() => runAction("pull")} />
              <MenuRow label="Push" icon="arrow-up" disabled={snapshot().busy} onPress={() => runAction("push")} />
              <MenuRow
                label="Stash (including untracked)"
                icon="archive"
                disabled={snapshot().busy}
                onPress={() => runAction("stash")}
              />
              <MenuRow
                label="Pop stash"
                icon="undo"
                disabled={snapshot().busy}
                onPress={() => runAction("stash-pop")}
              />
              <Divider />
              <MenuRow
                label="Undo last commit"
                icon="undo"
                disabled={snapshot().busy || !snapshot().commit.canUndo}
                hint={snapshot().commit.undoReason ?? ""}
                onPress={() =>
                  showToastResult(model.client.undoCommit(cwd()), "Could not undo the last commit.")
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
            accessibilityLabel={`${item.label} tab`}
            onPress={() => {
              tab.set(item.id);
              error.set(null);
            }}
            class={`flex cursor-pointer items-center border-b-2 px-2 py-1.5 font-mono text-xs ${
              tab() === item.id
                ? "border-b-primary font-bold text-foreground"
                : "border-b-transparent text-muted-foreground hover:text-foreground"
            }`}
          >
            <Text class="font-mono text-xs">{item.label}</Text>
          </View>
        ))}
      </View>

      <If when={loading()}>
        <View class="flex flex-row items-center gap-2">
          <Spinner variant="matrix" size="sm" accessibilityLabel="Loading Git panel" />
          <Text class="font-mono text-xs text-muted-foreground">Loading…</Text>
        </View>
      </If>
      <If when={error() !== null}>
        <View class="flex flex-col gap-1 border border-destructive bg-background p-2">
          <Text class="font-mono text-[11px] text-destructive">{error() ?? ""}</Text>
          <Button
            label="Try again"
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
              title="Nothing to commit"
              description="Working tree clean"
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
                      accessibilityLabel={`Select ${file.path}`}
                      onPress={() =>
                        chosen.update((current) => ({
                          ...current,
                          [file.path]: !checked,
                        }))
                      }
                      class="flex h-8 w-7 shrink-0 cursor-pointer items-center justify-center hover:bg-secondary"
                    >
                      <Text class="font-mono text-xs text-foreground">
                        {checked ? "[x]" : "[ ]"}
                      </Text>
                    </View>
                    <View
                      role="button"
                      focusable
                      accessibilityLabel={`Inspect ${file.path}`}
                      onPress={() => loadDiff(file.path, file.staged && !file.unstaged)}
                      class="flex min-h-8 min-w-0 flex-1 cursor-pointer flex-row items-center gap-2 px-1 py-1 hover:bg-secondary"
                    >
                      <Text class="w-6 shrink-0 font-mono text-[11px] font-bold text-primary">
                        {statusCode(file)}
                      </Text>
                      <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                        {file.path}
                      </Text>
                      <If when={file.staged}>
                        <Badge label="Staged" variant="secondary" />
                      </If>
                      <If when={file.unstaged || file.untracked}>
                        <Badge label="Working" variant="outline" />
                      </If>
                      <If when={!file.binary}>
                        <Text class="shrink-0 font-mono text-[11px] text-primary">{`+${file.added}`}</Text>
                        <Text class="shrink-0 font-mono text-[11px] text-destructive">{`−${file.removed}`}</Text>
                      </If>
                    </View>
                  </View>
                );
              })}
            </View>
            <If when={activeChosen()}>
              <View class="flex w-full flex-row flex-wrap items-center gap-1.5 border border-border bg-secondary p-1.5">
                <Button label="Stage selected" variant="outline" size="xs" onPress={stageSelected} />
                <Button label="Unstage" variant="outline" size="xs" onPress={unstageSelected} />
                <Button label="Discard unstaged…" variant="destructive" size="xs" onPress={discardSelected} />
              </View>
            </If>
            <View class="flex w-full flex-col gap-1">
              <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                COMMIT MESSAGE
              </Text>
              <Input
                value={commitMessage()}
                placeholder="Commit message"
                accessibilityLabel="Commit message"
                autoCorrect={false}
                submitBehavior="submit"
                class="h-8 w-full"
                onChange={(event) => commitMessage.set(event.value)}
                onSubmit={commitStaged}
              />
              <View class="flex flex-row items-center gap-2">
                <Button
                  label="Commit staged"
                  variant="default"
                  size="sm"
                  loading={snapshot().busy}
                  disabled={
                    commitMessage().trim().length === 0 ||
                    !snapshot().commit.canCommit ||
                    snapshot().busy
                  }
                  onPress={commitStaged}
                />
                <Text class="font-mono text-[11px] text-muted-foreground">
                  {snapshot().commit.commitReason ?? `${snapshot().commit.stagedCount} staged`}
                </Text>
              </View>
            </View>
            <If when={files().some((file) => `${file.index}${file.worktree}`.includes("U"))}>
              <Text class="font-mono text-[11px] text-destructive">
                Resolve conflicting files in your editor, then stage.
              </Text>
            </If>
            <If when={selectedFile() !== null}>
              <View class="flex w-full flex-col gap-1 border-t border-border pt-2">
                <View class="flex w-full flex-row items-center gap-2">
                  <Text class="font-mono text-[11px] font-bold text-muted-foreground">
                    {selectedStaged() ? "STAGED" : "WORKING TREE"}
                  </Text>
                  <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-foreground">
                    {selectedFile() ?? ""}
                  </Text>
                  <Button
                    label="Preview"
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
                </View>
                <If when={diffError() !== null}>
                  <Text class="font-mono text-[11px] text-destructive">{diffError() ?? ""}</Text>
                </If>
                <If when={diffText().length > 0}>
                  <DiffView
                    patch={diffText()}
                    layout="unified"
                    inline="word"
                    indicators="classic"
                    contextLines={3}
                    maxHeight={300}
                    class="w-full"
                  />
                </If>
                <If when={diffText().length === 0 && diffError() === null && !diffLoading()}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    No textual difference.
                  </Text>
                </If>
                <If when={diffCut()}>
                  <Text class="font-mono text-[11px] text-muted-foreground">Diff truncated.</Text>
                </If>
              </View>
            </If>
          </If>
        </View>
      </If>

      <If when={tab() === "history"}>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <If when={entries().length === 0 && !loading() && error() === null}>
            <EmptyState icon="clock" title="No commits yet" description="This repository has no commits." />
          </If>
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {entries().map((entry) => (
              <View
                role="button"
                focusable
                accessibilityLabel={`Commit ${entry.shortHash} ${entry.subject}`}
                onPress={() => {
                  selectedCommit.set(entry);
                  Promise.resolve(Clipboard.writeText(entry.hash))
                    .then((result) => {
                      if (result === "failed") {
                        model.toast("Could not copy the commit hash.", undefined, "danger");
                      } else {
                        model.toast(`Copied commit ${entry.shortHash} hash`);
                      }
                    })
                    .catch(() => model.toast("Could not copy the commit hash.", undefined, "danger"));
                }}
                class="flex min-h-8 w-full min-w-0 cursor-pointer flex-col gap-0.5 border-b border-border px-2 py-1.5 last:border-b-0 hover:bg-secondary"
              >
                <View class="flex w-full min-w-0 flex-row items-center gap-2">
                  <Text class="shrink-0 font-mono text-[11px] font-bold text-primary">
                    {entry.shortHash}
                  </Text>
                  <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                    {entry.subject}
                  </Text>
                </View>
                <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                  {`${entry.author} · ${entry.date}`}
                </Text>
              </View>
            ))}
          </View>
          <If when={selectedCommit() !== null}>
            <View class="flex w-full flex-col gap-1 border border-border bg-card p-2">
              <Text class="font-mono text-xs font-bold text-foreground">
                {selectedCommit()?.subject ?? ""}
              </Text>
              <Text class="font-mono text-[11px] text-muted-foreground">
                {`${selectedCommit()?.hash ?? ""} · ${selectedCommit()?.author ?? ""} · ${selectedCommit()?.date ?? ""}`}
              </Text>
            </View>
          </If>
        </View>
      </If>

      <If when={tab() === "branches"}>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <Button label="Create & switch branch…" variant="outline" size="xs" onPress={createBranch} />
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {branches().map((branch) => (
              <View class="flex min-h-9 w-full min-w-0 flex-row items-center gap-1.5 border-b border-border px-2 py-1.5 last:border-b-0">
                <Text class="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                  {branch.name}
                </Text>
                <If when={branch.current}>
                  <Badge label="Current" variant="accent" />
                </If>
                <If when={!branch.current}>
                  <Button
                    label="Switch"
                    variant="outline"
                    size="xs"
                    onPress={() => branchAction("switch", branch.name)}
                  />
                </If>
                <If when={!branch.current}>
                  <Button
                    label="Merge…"
                    variant="ghost"
                    size="xs"
                    onPress={() =>
                      model.confirm({
                        title: "Merge branch?",
                        body: `Merge ${branch.name} into ${repo().branch ?? "current branch"}?`,
                        confirmLabel: "Merge",
                        onConfirm: () => branchAction("merge", branch.name),
                      })
                    }
                  />
                </If>
                <If when={!branch.current && branch.merged}>
                  <Button
                    label="Delete…"
                    variant="ghost"
                    size="xs"
                    onPress={() =>
                      model.confirm({
                        title: "Delete branch?",
                        body: `Delete merged branch ${branch.name}? Worktrees are kept.`,
                        confirmLabel: "Delete",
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
          <Text class="font-mono text-[11px] text-muted-foreground">
            Git uses its own credentials. Do not put passwords in remote URLs.
          </Text>
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {remotes().map((remote) => (
              <View class="flex min-h-9 w-full min-w-0 flex-row items-center gap-2 border-b border-border px-2 py-1.5 last:border-b-0">
                <Text class="shrink-0 font-mono text-xs font-bold text-foreground">
                  {remote.name}
                </Text>
                <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
                  {remote.url}
                </Text>
                <Button
                  label="Remove…"
                  variant="destructive"
                  size="xs"
                  onPress={() =>
                    model.confirm({
                      title: "Remove remote?",
                      body: `Remove ${remote.name}? Local branches and commits are kept.`,
                      confirmLabel: "Remove",
                      danger: true,
                      onConfirm: () => {
                        if (model.client.gitRemoteAction) {
                          showToastResult(
                            model.client.gitRemoteAction(cwd(), "remove", remote.name, null),
                            "Could not remove this remote.",
                          );
                        }
                      },
                    })
                  }
                />
              </View>
            ))}
          </View>
          <Button label="Add remote…" variant="outline" size="xs" onPress={addRemote} />
        </View>
      </If>

      <If when={tab() === "worktrees"}>
        <View class="flex w-full min-w-0 flex-col gap-2">
          <Text class="font-mono text-[11px] leading-relaxed text-muted-foreground">
            Parallel conversations sharing a folder can overlap. A worktree isolates files and the Git index while sharing repository history.
          </Text>
          <If when={snapshot().worktrees.worktrees.length === 0}>
            <EmptyState
              icon="git-merge"
              title="No worktrees"
              description={snapshot().worktrees.reason ?? "No additional worktrees exist for this repository."}
            />
          </If>
          <View class="flex w-full min-w-0 flex-col border border-border bg-background">
            {snapshot().worktrees.worktrees.map((worktree) => (
              <View class="flex min-h-9 w-full min-w-0 flex-col gap-1 border-b border-border px-2 py-1.5 last:border-b-0">
                <View class="flex w-full min-w-0 flex-row items-center gap-2">
                  <Text class="min-w-0 flex-1 truncate font-mono text-xs font-bold text-foreground">
                    {worktree.branch ?? "Detached HEAD"}
                  </Text>
                  <If when={worktree.isCurrent}>
                    <Badge label="Current" variant="accent" />
                  </If>
                </View>
                <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                  {worktree.path}
                </Text>
                <View class="flex flex-row flex-wrap items-center gap-1.5">
                  <Button
                    label="Open project"
                    variant="outline"
                    size="xs"
                    onPress={() => void model.addProject(worktree.path)}
                  />
                  <Button
                    label="Remove…"
                    variant="destructive"
                    size="xs"
                    disabled={!worktree.canRemove || snapshot().busy}
                    onPress={() =>
                      model.confirm({
                        title: "Remove worktree?",
                        body: `Remove ${worktree.path}? Only a clean worktree without active conversations can be removed; the branch and history are kept.`,
                        confirmLabel: "Remove",
                        danger: true,
                        onConfirm: () =>
                          showToastResult(
                            model.client.removeWorktree(cwd(), worktree.path),
                            "Could not remove this worktree.",
                          ),
                      })
                    }
                  />
                </View>
                <If when={worktree.removeReason && !worktree.canRemove}>
                  <Text class="font-mono text-[11px] text-muted-foreground">
                    {worktree.removeReason}
                  </Text>
                </If>
              </View>
            ))}
          </View>
          <Button label="New isolated worktree…" variant="outline" size="xs" onPress={newWorktree} />
        </View>
      </If>
    </View>
    </If>
  );
}

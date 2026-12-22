import { cleanup, Clipboard, effect, keymap, openUrl, platform, signal, Storage, Text, View, windowSize } from "nsh";
import { pickSavePath } from "nsh/desktop";
import {
  Button,
  Checkbox,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  PixelIcon,
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "nsh-glyph";
import type { AppModel } from "./app-model";
import { prettyShortcut } from "./shortcuts";
import { compactUi, tr } from "./i18n";
import { baseName, Divider, IconButton, MenuPanel, MenuRow, WithTooltip } from "./ui-kit";
import { parseJson } from "./workspace-state";
import type { GitFileRow, ProjectScriptRow } from "./workspace-types";

export async function exportSessionFile(
  model: AppModel,
  format: "md" | "html",
  idOverride?: string,
) {
  const id = idOverride ?? model.activeId();
  if (!id) {
    model.toast("There is no session yet.", undefined, "danger");
    return;
  }
  const current = model.state();
  const title =
    (id === current.activeId
      ? current.title
      : current.sessions.find((session) => session.id === id)?.title) ||
    "conversation";
  const fileName = `${title.replace(/[^\w.-]+/g, "-").replace(/^-+|-+$/g, "") || "conversation"}.${format}`;
  let destination: string | null = null;
  try {
    destination = await pickSavePath({
      fileName,
      title: "Export conversation",
      buttonLabel: "Export",
      filters: [
        {
          name: format === "md" ? "Markdown" : "Web page",
          extensions: [format],
        },
      ],
      directory: model.state().cwd || null,
    });
  } catch {
    destination = null;
  }
  if (destination === null && model.client.exportSession) {
    const raw = model.client.exportSession(id, format, null);
    const result = parseJson<{ ok: boolean; text?: string; error?: string }>(raw, {
      ok: false,
    });
    if (!result.ok) {
      model.toast(result.error ?? "Could not export this session.", undefined, "danger");
      return;
    }
    if (result.text) {
      await Promise.resolve(Clipboard.writeText(result.text)).catch(() => "failed");
      model.toast("The save dialog is unavailable; the export was copied instead.");
      return;
    }
  }
  if (!destination) {
    return;
  }
  const raw = model.client.exportSession?.(id, format, destination) ?? "";
  const result = parseJson<{ ok: boolean; path?: string; error?: string }>(raw, {
    ok: false,
    error: "Export is not available in this host build.",
  });
  if (result.ok) {
    model.toast(`Exported to ${result.path ?? destination}`);
  } else {
    model.toast(result.error ?? "Could not export this session.", undefined, "danger");
  }
}

const EDITOR_LABELS: Record<string, string> = {
  code: "VS Code",
  cursor: "Cursor",
  windsurf: "Windsurf",
  zed: "Zed",
};

const SCRIPTS_DESCRIPTION =
  "Commands you run often in this project. Run starts one in a terminal of the conversation's folder; nothing is sent to the model. They are kept in your Freehand settings, not in the repository.";

type QuickGitAction = "commit" | "commit-push" | "push" | "pull" | "view-pr";

interface QuickGit {
  action: QuickGitAction;
  label: string;
  description: string;
}

const blankScript = (): ProjectScriptRow => ({ name: "", command: "", setup: false });

export function MainHeader(props: { model: AppModel }) {
  const model = props.model;
  const narrowTerminal = () =>
    platform.idiom === "terminal" && windowSize().width < 960;
  const sessionMenuOpen = signal(false);
  const workspaceMenuOpen = signal(false);
  const workspaceView = signal<"overview" | "scripts">("overview");
  const editing = signal(false);
  const editValue = signal("");
  const editorId = signal("code");
  const scripts = signal<ProjectScriptRow[]>([]);
  const scriptsOpen = signal(false);
  const scriptDraft = signal<ProjectScriptRow[]>([]);
  let lastActive: string | null = null;
  let lastScriptsKey = "";

  const snapshot = () => model.state();
  const active = () => snapshot().activeId !== null;
  const currentSession = () =>
    snapshot().sessions.find((session) => session.id === snapshot().activeId) ?? null;
  const title = () =>
    active()
      ? snapshot().title && snapshot().title !== "NO SESSION"
        ? snapshot().title
        : currentSession()?.title ?? tr("Untitled", "未命名")
      : tr("New conversation");
  const projectName = () => {
    const current = snapshot();
    const activeRow = current.activeId
      ? current.sessions.find((session) => session.id === current.activeId)
      : undefined;
    if (
      activeRow?.noProject ||
      (current.activeId &&
        (current.conversations ?? []).some((session) => session.id === current.activeId))
    ) {
      return tr("No project", "无项目");
    }
    if (current.currentProject.name) {
      return current.currentProject.name;
    }
    return current.cwd ? baseName(current.cwd) : tr("No project", "无项目");
  };
  const projectCwd = () => snapshot().cwd || snapshot().currentProject.cwd || "";

  const readEditorPref = () => {
    Promise.resolve(Storage.getItem("dotcode.editor"))
      .then((raw) => {
        if (raw && raw.trim()) {
          editorId.set(raw.trim());
        }
      })
      .catch(() => {});
  };
  readEditorPref();

  const loadScripts = (cwd: string) => {
    if (!cwd || !model.client.getProjectScripts) {
      scripts.set([]);
      return;
    }
    try {
      const parsed = parseJson<{ ok?: boolean; items?: ProjectScriptRow[]; error?: string }>(
        model.client.getProjectScripts(cwd),
        { ok: false },
      );
      scripts.set(parsed.ok ? parsed.items ?? [] : []);
    } catch {
      scripts.set([]);
    }
  };

  effect(() => {
    const id = model.state().activeId;
    if (id !== lastActive) {
      lastActive = id;
      editing.set(false);
    }
  });

  effect(() => {
    const current = snapshot();
    const key = `${current.activeId ?? ""}|${projectCwd()}`;
    if (key === lastScriptsKey) {
      return;
    }
    lastScriptsKey = key;
    loadScripts(projectCwd());
  });

  effect(() => {
    if (workspaceMenuOpen()) {
      readEditorPref();
    }
  });

  effect(() => {
    const unbind = keymap.bind(
      "f2",
      () => {
        if (model.activeId() && !editing()) {
          const current = model.state();
          const session = current.sessions.find((item) => item.id === current.activeId);
          editValue.set(session?.title ?? current.title ?? "");
          editing.set(true);
        }
      },
      { when: "always" },
    );
    cleanup(unbind);
  });

  const startEdit = () => {
    if (!active()) {
      return;
    }
    editValue.set(title());
    editing.set(true);
  };

  const commitEdit = () => {
    const id = model.activeId();
    if (!id) {
      editing.set(false);
      return;
    }
    const next = editValue().trim();
    editing.set(false);
    if (!next || next === title()) {
      return;
    }
    if (!model.renameSession(id, next)) {
      model.toast("Could not rename this session.", undefined, "danger");
    }
  };

  const cancelEdit = () => {
    editing.set(false);
    editValue.set(title());
  };

  const copyText = async (text: string, message: string) => {
    try {
      const result = await Promise.resolve(Clipboard.writeText(text));
      if (result === "failed") {
        model.toast("Could not copy to the clipboard.", undefined, "danger");
        return false;
      }
      model.toast(message);
      return true;
    } catch {
      model.toast("Could not copy to the clipboard.", undefined, "danger");
      return false;
    }
  };

  const lastAssistantText = () => {
    const events = snapshot().events;
    for (let index = events.length - 1; index >= 0; index -= 1) {
      if (events[index].kind === "assistant" && events[index].text.trim().length > 0) {
        return events[index].text;
      }
    }
    return "";
  };

  const openEditor = async () => {
    const current = snapshot();
    if (!current.cwd) {
      model.toast("Choose a project first.", undefined, "danger");
      return;
    }
    if (!model.client.fileAction) {
      model.toast("Opening an editor is not available in this host build.", undefined, "danger");
      return;
    }
    let editor = "code";
    try {
      editor = (await Promise.resolve(Storage.getItem("dotcode.editor"))) || "code";
      editorId.set(editor);
    } catch {
      editor = "code";
    }
    const raw = model.client.fileAction("work", ".", "editor", editor);
    const result = parseJson<{ ok: boolean; error?: string }>(raw, { ok: false });
    if (!result.ok) {
      model.toast(result.error ?? "Could not open the editor.", undefined, "danger");
    }
  };

  const closeMenus = () => {
    sessionMenuOpen.set(false);
    workspaceMenuOpen.set(false);
    workspaceView.set("overview");
  };

  const contextUsage = () => {
    const current = snapshot();
    const parts: string[] = [];
    if (current.contextTokens > 0) {
      parts.push(
        current.contextWindow
          ? `${current.contextTokens} of ${current.contextWindow} tokens in context`
          : `${current.contextTokens} tokens in context`,
      );
    }
    if (current.costUsd !== null) {
      parts.push(`$${current.costUsd.toFixed(4)}`);
    }
    const session = currentSession();
    return parts.length > 0 ? parts.join(" · ") : session?.model ?? "";
  };

  const gitTarget = () => {
    const current = snapshot();
    const git = current.git;
    const to =
      git.upstream ||
      (git.remote && git.branch ? `${git.remote}/${git.branch}` : "") ||
      git.remote ||
      "";
    return to || "remote";
  };

  const quickGit = (): QuickGit | null => {
    const current = snapshot();
    const git = current.git;
    const commit = current.commit;
    if (!(git.isRepo || commit.isRepo)) {
      return null;
    }
    const changes = Math.max(
      commit.stagedCount + commit.unstagedCount + commit.untrackedCount,
      git.stagedCount + git.unstagedCount + git.untrackedCount + git.conflictCount,
    );
    const branch = git.branch ?? "";
    const to = gitTarget();
    const remote = git.remote || (git.hasRemote ? "origin" : "");
    const hasRemote = Boolean(remote || git.hasRemote || git.upstream);
    if (changes > 0) {
      if (hasRemote && git.behind === 0) {
        const label = `Commit all changes and push to ${to}`;
        return { action: "commit-push", label, description: label };
      }
      const label = `Commit all ${changes} changed files on ${branch}`;
      return { action: "commit", label, description: label };
    }
    if (git.ahead > 0) {
      const label = `Push ${git.ahead} commits to ${to}`;
      return { action: "push", label, description: label };
    }
    if (git.behind > 0) {
      const label = `Pull ${git.behind} commits from ${to}`;
      return { action: "pull", label, description: label };
    }
    const prUrl = current.review.status.pr?.url ?? "";
    if (prUrl) {
      return { action: "view-pr", label: prUrl, description: prUrl };
    }
    return null;
  };

  const commitAll = (action: "commit" | "commit-push", description: string) => {
    const cwd = snapshot().cwd || snapshot().currentProject.cwd;
    if (!cwd) {
      model.toast("Choose a project first.", undefined, "danger");
      return;
    }
    if (!model.client.commit || !model.client.gitFiles) {
      model.toast("Git commits are not available in this host build.", undefined, "danger");
      return;
    }
    model.prompt({
      title: "Commit message",
      body: description,
      value: "",
      placeholder: "Commit message",
      confirmLabel: "Continue",
      onConfirm: (value) => {
        const message = value.trim();
        if (!message) {
          model.toast("Write a commit message.", undefined, "danger");
          return;
        }
        const files = parseJson<{ ok?: boolean; files?: GitFileRow[]; error?: string }>(
          model.client.gitFiles?.(cwd) ?? "",
          { ok: false },
        );
        if (!files.ok) {
          model.toast(files.error ?? "Could not read the changed files.", undefined, "danger");
          return;
        }
        const paths = (files.files ?? []).map((file) => file.path).filter(Boolean);
        if (paths.length > 0) {
          if (!model.client.stagePaths) {
            model.toast("Staging files is not available in this host build.", undefined, "danger");
            return;
          }
          const staged = parseJson<{ ok?: boolean; error?: string }>(
            model.client.stagePaths(cwd, paths),
            { ok: false },
          );
          if (!staged.ok) {
            model.toast(staged.error ?? "Could not stage the changed files.", undefined, "danger");
            return;
          }
        }
        const committed = parseJson<{ ok?: boolean; error?: string }>(
          model.client.commit?.(cwd, message) ?? "",
          { ok: false },
        );
        if (!committed.ok) {
          model.refresh();
          model.toast(committed.error ?? "Could not commit.", undefined, "danger");
          return;
        }
        if (action === "commit-push") {
          const pushed = parseJson<{ ok?: boolean; error?: string }>(
            model.client.gitAction(cwd, "push"),
            { ok: false },
          );
          model.refresh();
          if (!pushed.ok) {
            model.toast(pushed.error ?? "Committed, but the push failed.", undefined, "danger");
            return;
          }
          model.toast("Committed and pushed");
          return;
        }
        model.refresh();
        model.toast("Committed");
      },
    });
  };

  const confirmPush = () => {
    const current = snapshot();
    const cwd = current.cwd || current.currentProject.cwd;
    if (!cwd) {
      model.toast("Choose a project first.", undefined, "danger");
      return;
    }
    const branch = current.git.branch ?? "";
    const to = gitTarget();
    model.confirm({
      title: "Push?",
      body: `${current.git.ahead} commits on ${branch} go to ${to}.`,
      confirmLabel: "Push",
      onConfirm: () => {
        const result = parseJson<{ ok?: boolean; error?: string }>(
          model.client.gitAction(cwd, "push"),
          { ok: false },
        );
        model.refresh();
        if (result.ok) {
          model.toast("Pushed");
        } else {
          model.toast(result.error ?? "Could not push.", undefined, "danger");
        }
      },
    });
  };

  const confirmPull = () => {
    const current = snapshot();
    const cwd = current.cwd || current.currentProject.cwd;
    if (!cwd) {
      model.toast("Choose a project first.", undefined, "danger");
      return;
    }
    const branch = current.git.branch ?? "";
    const to = gitTarget();
    model.confirm({
      title: "Pull?",
      body: `Fast-forward ${branch} to ${to}.`,
      confirmLabel: "Pull",
      onConfirm: () => {
        const result = parseJson<{ ok?: boolean; error?: string }>(
          model.client.gitAction(cwd, "pull"),
          { ok: false },
        );
        model.refresh();
        if (result.ok) {
          model.toast("Pulled");
        } else {
          model.toast(result.error ?? "Could not pull.", undefined, "danger");
        }
      },
    });
  };

  const runQuickGit = (quick: QuickGit) => {
    closeMenus();
    if (quick.action === "commit" || quick.action === "commit-push") {
      commitAll(quick.action, quick.description);
    } else if (quick.action === "push") {
      confirmPush();
    } else if (quick.action === "pull") {
      confirmPull();
    } else {
      void Promise.resolve(openUrl(quick.description)).catch(() =>
        model.toast("Could not open the pull request.", undefined, "danger"),
      );
    }
  };

  const openScriptsMenu = () => {
    loadScripts(projectCwd());
    workspaceView.set("scripts");
  };

  const openScriptEditor = () => {
    closeMenus();
    const current = scripts().map((item) => ({ ...item }));
    scriptDraft.set(current.length > 0 ? current : [blankScript()]);
    scriptsOpen.set(true);
  };

  const updateDraft = (index: number, patch: Partial<ProjectScriptRow>) => {
    scriptDraft.update((rows) =>
      rows.map((row, position) => (position === index ? { ...row, ...patch } : row)),
    );
  };

  const removeDraftRow = (index: number) => {
    scriptDraft.update((rows) => rows.filter((_, position) => position !== index));
  };

  const addDraftRow = () => {
    scriptDraft.update((rows) => [...rows, blankScript()]);
  };

  const saveScripts = () => {
    const cwd = projectCwd();
    if (!cwd) {
      model.toast("Choose a project first.", undefined, "danger");
      return;
    }
    if (!model.client.saveProjectScripts) {
      model.toast("Saving project scripts is not available in this host build.", undefined, "danger");
      return;
    }
    const items = scriptDraft().filter(
      (item) => item.name.trim().length > 0 || item.command.trim().length > 0,
    );
    const result = parseJson<{ ok?: boolean; items?: ProjectScriptRow[]; error?: string }>(
      model.client.saveProjectScripts(cwd, JSON.stringify(items)),
      { ok: false },
    );
    if (!result.ok) {
      model.toast(result.error ?? "Could not save the scripts.", undefined, "danger");
      return;
    }
    scripts.set(result.items ?? items);
    scriptsOpen.set(false);
    model.toast("Scripts saved");
  };

  const runScript = (item: ProjectScriptRow) => {
    closeMenus();
    let sid = model.activeId();
    if (!sid) {
      const cwd = projectCwd();
      if (!model.client.createSession) {
        model.toast("Open a conversation before running a script.", undefined, "danger");
        return;
      }
      const created = parseJson<{ ok?: boolean; id?: string; error?: string }>(
        model.client.createSession(cwd),
        { ok: false },
      );
      if (!created.ok || !created.id) {
        model.toast(created.error ?? "Open a conversation before running a script.", undefined, "danger");
        return;
      }
      sid = created.id;
      model.refresh();
      model.client.select(sid);
      model.refresh();
    }
    if (!sid) {
      model.toast("Open a conversation before running a script.", undefined, "danger");
      return;
    }
    model.runInTerminal(item.command, item.name);
  };

  const terminalShortcut = () => prettyShortcut(model.shortcut("terminal")) || "";
  const editorLabel = () => {
    const name = EDITOR_LABELS[editorId()];
    return name ? `Open in ${name}` : "Open in editor";
  };

  return (
    <View testID="main-header" class="flex w-full shrink-0 flex-col">
      <View
        class={`flex w-full min-w-0 flex-row items-center gap-2 border-b border-border bg-background px-3 ${
          compactUi() ? "py-1.5" : "py-2"
        }`}
      >
        <If when={narrowTerminal() || model.sidebarHidden()}>
          <IconButton
            icon="menu"
            terminalGlyph="≡"
            label={narrowTerminal() ? tr("Open navigation") : tr("Show the sidebar")}
            tooltipPlacement="bottom"
            tooltipAlign="start"
            onPress={() => {
              if (narrowTerminal()) {
                model.paletteOpen.set(true);
                return;
              }
              model.sidebarHidden.set(false);
            }}
          />
        </If>
        <View class="flex min-w-0 flex-1 flex-row items-center gap-2">
          <Text
            testID="header-crumb"
            class="shrink-0 font-mono text-[11px] text-muted-foreground"
          >
            {projectName()}
          </Text>
          <If when={!editing()}>
            <View
              role="button"
              focusable={active()}
              accessibilityLabel="Rename session"
              onPress={startEdit}
              class={`min-w-0 truncate ${
                active() ? "cursor-text hover:bg-secondary" : ""
              } px-1 py-0.5`}
            >
              <Text
                testID="active-title"
                class={`min-w-0 truncate font-mono text-sm font-bold ${
                  snapshot().activeArchived ? "text-muted-foreground" : "text-foreground"
                }`}
              >
                {title()}
              </Text>
            </View>
          </If>
          <If when={editing()}>
            <Input
              testID="title-input"
              value={editValue()}
              accessibilityLabel="Session title"
              autoFocus
              selectTextOnFocus
              autoCorrect={false}
              submitBehavior="submit"
              class="h-7 min-w-[220px] max-w-[420px] flex-1"
              onChange={(event) => editValue.set(event.value)}
              onSubmit={commitEdit}
              onBlur={commitEdit}
              onKeyPress={(event) => {
                if (event.key === "Escape") {
                  cancelEdit();
                }
              }}
            />
          </If>
        </View>
        <View class="flex shrink-0 flex-row items-center gap-1">
          <Popover
            placement="bottom"
            align="end"
            open={sessionMenuOpen()}
            onOpenChange={({ open }) => sessionMenuOpen.set(open)}
          >
            <WithTooltip label={tr("Session menu")} placement="bottom" align="end">
              <PopoverTrigger
                label={null}
                accessibilityLabel={tr("Session menu")}
                disabled={!active()}
                class={
                  platform.idiom === "terminal"
                    ? "flex h-7 items-center px-2 hover:bg-secondary"
                    : "flex h-8 w-8 items-center justify-center hover:bg-secondary"
                }
              >
                <If when={platform.idiom === "terminal"}>
                  <Text class="font-mono text-[11px] text-muted-foreground">{`[${tr("Session")} ▾]`}</Text>
                </If>
                <If when={platform.idiom !== "terminal"}>
                  <PixelIcon name="more-vertical" size="sm" tone="muted" />
                </If>
              </PopoverTrigger>
            </WithTooltip>
            <PopoverContent contentClass="min-w-[260px] p-0">
              <MenuPanel>
                <If when={contextUsage().length > 0}>
                  <MenuRow label={contextUsage()} disabled />
                  <Divider />
                </If>
                <MenuRow
                  label={tr("Undo those changes")}
                  icon="undo"
                  disabled={!active() || snapshot().busy}
                  onPress={() => {
                    closeMenus();
                    model.undoAllChanges();
                  }}
                />
                <MenuRow
                  label={tr("Go back to an earlier message")}
                  icon="arrow-left-box"
                  disabled={!active() || snapshot().busy}
                  onPress={() => {
                    closeMenus();
                    model.requestLatestRewind();
                  }}
                />
                <MenuRow
                  label={tr("Look inside the model's context")}
                  icon="file-text"
                  disabled={!active()}
                  onPress={() => {
                    closeMenus();
                    model.openDrawer("context", null);
                  }}
                />
                <MenuRow
                  label={tr("Copy the last reply")}
                  icon="copy"
                  disabled={!active() || lastAssistantText().length === 0}
                  onPress={() => {
                    closeMenus();
                    model.copyLastReply();
                  }}
                />
                <MenuRow
                  label="Copy working directory"
                  icon="folder"
                  disabled={snapshot().cwd.length === 0}
                  onPress={() => {
                    closeMenus();
                    void copyText(snapshot().cwd, "working directory copied");
                  }}
                />
                <Divider />
                <MenuRow
                  label="Rename"
                  icon="pencil"
                  disabled={!active()}
                  onPress={() => {
                    closeMenus();
                    startEdit();
                  }}
                />
                <MenuRow
                  label={currentSession()?.pinned ? "Unpin" : "Pin to the top"}
                  icon="bookmark"
                  disabled={!active()}
                  onPress={() => {
                    const id = model.activeId();
                    closeMenus();
                    if (id) {
                      model.pinSession(id, !(currentSession()?.pinned ?? false));
                    }
                  }}
                />
                <MenuRow
                  label={currentSession()?.archived ? "Unarchive" : "Archive"}
                  icon="archive"
                  disabled={!active()}
                  onPress={() => {
                    const id = model.activeId();
                    closeMenus();
                    if (id) {
                      model.archiveSession(id, !(currentSession()?.archived ?? false));
                    }
                  }}
                />
                <MenuRow
                  label="Export as Markdown"
                  icon="download"
                  disabled={!active()}
                  onPress={() => {
                    closeMenus();
                    void exportSessionFile(model, "md");
                  }}
                />
                <MenuRow
                  label="Export as a web page"
                  icon="download"
                  disabled={!active()}
                  onPress={() => {
                    closeMenus();
                    void exportSessionFile(model, "html");
                  }}
                />
                <Divider />
                <MenuRow
                  label="Delete"
                  icon="trash"
                  danger
                  disabled={!active()}
                  onPress={() => {
                    const id = model.activeId();
                    closeMenus();
                    if (id) {
                      model.deleteSession(id);
                    }
                  }}
                />
              </MenuPanel>
            </PopoverContent>
          </Popover>

          <Popover
            placement="bottom"
            align="end"
            open={workspaceMenuOpen()}
            onOpenChange={({ open }) => {
              workspaceMenuOpen.set(open);
              if (open) {
                workspaceView.set("overview");
                readEditorPref();
                loadScripts(projectCwd());
              } else {
                workspaceView.set("overview");
              }
            }}
          >
            <WithTooltip label={tr("Workspace overview")} placement="bottom" align="end">
              <PopoverTrigger
                label={null}
                accessibilityLabel={tr("Workspace overview")}
                disabled={!snapshot().cwd && !active()}
                class={
                  platform.idiom === "terminal"
                    ? "flex h-7 items-center px-2 hover:bg-secondary"
                    : "flex h-8 w-8 items-center justify-center hover:bg-secondary"
                }
              >
                <If when={platform.idiom === "terminal"}>
                  <Text class="font-mono text-[11px] text-muted-foreground">{`[${tr("Workspace")} ▾]`}</Text>
                </If>
                <If when={platform.idiom !== "terminal"}>
                  <PixelIcon name="folder" size="sm" tone="muted" />
                </If>
              </PopoverTrigger>
            </WithTooltip>
            <PopoverContent contentClass="min-w-[260px] p-0">
              <If when={workspaceView() === "scripts"}>
                <MenuPanel>
                  {scripts().map((item) => (
                    <MenuRow
                      label={item.name || item.command || "Run script"}
                      icon="terminal"
                      onPress={() => runScript(item)}
                    />
                  ))}
                  <If when={scripts().length > 0}>
                    <Divider />
                  </If>
                  <MenuRow
                    label={scripts().length > 0 ? "Edit scripts…" : "Add script…"}
                    icon={scripts().length > 0 ? "pencil" : "plus"}
                    onPress={openScriptEditor}
                  />
                </MenuPanel>
              </If>
              <If when={workspaceView() !== "scripts"}>
                <MenuPanel>
                  <MenuRow
                    label="Files"
                    icon="folder"
                    hint={prettyShortcut(model.shortcut("files"))}
                    onPress={() => {
                      closeMenus();
                      model.openDrawer("files");
                    }}
                  />
                  <If when={active()}>
                    <MenuRow
                      label="Changes"
                      icon="pencil"
                      hint={(() => {
                        const checkpoint = snapshot().checkpoints.find((item) => item.current);
                        return checkpoint && checkpoint.fileCount > 0
                          ? `${checkpoint.fileCount} file${checkpoint.fileCount === 1 ? "" : "s"}`
                          : "";
                      })()}
                      onPress={() => {
                        closeMenus();
                        model.openDrawer("changes");
                      }}
                    />
                  </If>
                  <MenuRow
                    label={model.terminalOpen() ? "Hide terminal" : "Terminal"}
                    icon="terminal"
                    hint={terminalShortcut()}
                    onPress={() => {
                      closeMenus();
                      model.terminalOpen.update((open) => !open);
                    }}
                  />
                  <If when={active()}>
                    <Divider />
                    <MenuRow
                      label={editorLabel()}
                      icon="code"
                      onPress={() => {
                        closeMenus();
                        void openEditor();
                      }}
                    />
                  </If>
                  <If when={snapshot().git.isRepo}>
                    <Divider />
                    <If when={active() && quickGit() !== null}>
                      <MenuRow
                        label={quickGit()!.label}
                        icon="git-branch"
                        onPress={() => runQuickGit(quickGit()!)}
                      />
                    </If>
                    <MenuRow
                      label="Git actions…"
                      icon="git-branch"
                      hint={snapshot().git.branch ?? ""}
                      onPress={() => {
                        closeMenus();
                        model.openDrawer("git");
                      }}
                    />
                  </If>
                  <If when={projectCwd().length > 0}>
                    <Divider />
                    <MenuRow
                      label="Project scripts…"
                      icon="terminal"
                      onPress={openScriptsMenu}
                    />
                  </If>
                </MenuPanel>
              </If>
            </PopoverContent>
          </Popover>

          <IconButton
            icon="layout"
            terminalGlyph={`[${tr("Panel")}]`}
            label={
              model.drawer() !== null
                ? tr("Hide the side panel", "隐藏侧栏面板")
                : tr("Show the side panel: changes, files, Git, preview", "显示侧栏面板：变更、文件、Git、预览")
            }
            tooltipPlacement="bottom"
            tooltipAlign="end"
            active={model.drawer() !== null}
            onPress={() => model.toggleDrawer()}
          />
        </View>
      </View>

      <Dialog
        open={scriptsOpen()}
        onOpenChange={({ open }) => {
          scriptsOpen.set(open);
        }}
      >
        <DialogContent showCloseButton={false} class="w-[720px] max-w-[720px]">
          <DialogHeader>
            <DialogTitle text="Project scripts" />
            <DialogDescription text={SCRIPTS_DESCRIPTION} />
          </DialogHeader>
          <DialogBody size="lg" gutter accessibilityLabel="Project scripts">
            <View class="flex w-full min-w-0 flex-col gap-2">
              {scriptDraft().map((item, index) => (
                <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border border-border bg-background p-2">
                  <Input
                    value={item.name}
                    placeholder="Name (Dev server)"
                    accessibilityLabel="Name (Dev server)"
                    autoCorrect={false}
                    class="h-8 min-w-[150px] flex-1"
                    onChange={(event) => updateDraft(index, { name: event.value })}
                  />
                  <Input
                    value={item.command}
                    placeholder="npm run dev"
                    accessibilityLabel="npm run dev"
                    autoCorrect={false}
                    class="h-8 min-w-[180px] flex-[2] font-mono"
                    onChange={(event) => updateDraft(index, { command: event.value })}
                  />
                  <Checkbox
                    checked={item.setup}
                    label="Run in new worktrees"
                    onCheckedChange={(event) => updateDraft(index, { setup: event.checked })}
                  />
                  <IconButton
                    icon="close"
                    terminalGlyph="×"
                    label="Remove"
                    onPress={() => removeDraftRow(index)}
                  />
                </View>
              ))}
              <View class="flex w-full flex-row">
                <Button
                  label="Add a script"
                  icon="plus"
                  variant="outline"
                  size="xs"
                  onPress={addDraftRow}
                />
              </View>
            </View>
          </DialogBody>
          <DialogFooter>
            <Button
              label="Cancel"
              variant="ghost"
              size="sm"
              onPress={() => scriptsOpen.set(false)}
            />
            <Button label="Save" size="sm" onPress={saveScripts} />
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </View>
  );
}

export function FindBar(props: { model: AppModel }) {
  const model = props.model;
  const matches = () => {
    const query = model.findQuery().trim().toLowerCase();
    if (!query) {
      return [];
    }
    return model
      .state()
      .events.map((event, index) => ({ event, index }))
      .filter(({ event }) => event.text.toLowerCase().includes(query));
  };
  const count = () => matches().length;
  const currentIndex = () =>
    count() === 0 ? 0 : Math.min(Math.max(model.findIndex(), 0), count() - 1);
  const step = (delta: number) => {
    const total = count();
    if (total === 0) {
      return;
    }
    model.findIndex.set((currentIndex() + delta + total) % total);
  };
  return (
    <View testID="find-bar" class="flex w-full shrink-0 flex-row items-center gap-2 border-b border-border bg-card px-3 py-1.5">
      <Input
        value={model.findQuery()}
        placeholder={tr("Find in this conversation")}
        accessibilityLabel={tr("Find in this conversation")}
        autoFocus
        autoCorrect={false}
        submitBehavior="submit"
        class="h-8 min-w-0 flex-1"
        onChange={(event) => {
          model.findQuery.set(event.value);
          model.findIndex.set(0);
        }}
        onSubmit={() => step(1)}
        onKeyPress={(event) => {
          if (event.key === "Escape") {
            model.findOpen.set(false);
            model.findQuery.set("");
          }
        }}
      />
      <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
        {count() === 0
          ? model.findQuery().trim().length > 0
            ? "none"
            : ""
          : `${currentIndex() + 1} of ${count()}`}
      </Text>
      <IconButton
        icon="chevron-up"
        terminalGlyph="↑"
        label="Previous match"
        tooltipPlacement="bottom"
        tooltipAlign="end"
        disabled={count() === 0}
        onPress={() => step(-1)}
      />
      <IconButton
        icon="chevron-down"
        terminalGlyph="↓"
        label="Next match"
        tooltipPlacement="bottom"
        tooltipAlign="end"
        disabled={count() === 0}
        onPress={() => step(1)}
      />
      <IconButton
        icon="close"
        terminalGlyph="×"
        label="Close find"
        tooltipPlacement="bottom"
        tooltipAlign="end"
        onPress={() => {
          model.findOpen.set(false);
          model.findQuery.set("");
        }}
      />
    </View>
  );
}

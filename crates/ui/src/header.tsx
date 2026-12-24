import { cleanup, Clipboard, effect, keymap, openUrl, platform, signal, Storage, Text, View, windowSize } from "nsh";
import { FileDialog } from "nsh/desktop";
import { t } from "nsh/i18n";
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
import { createPullRequest } from "./git-pr";
import { prettyShortcut } from "./shortcuts";
import { compactUi } from "./i18n";
import { baseName, Divider, IconButton, MenuPanel, MenuRow, WithTooltip } from "./ui-kit";
import { parseJson } from "./workspace-state";
import { findMatches } from "./transcript";
import type { GitFileRow, ProjectScriptRow } from "./workspace-types";

export async function exportSessionFile(
  model: AppModel,
  format: "md" | "html",
  idOverride?: string,
) {
  const id = idOverride ?? model.activeId();
  if (!id) {
    model.toast(t("header.export_no_session"), undefined, "danger");
    return;
  }
  const current = model.state();
  const fallbackTitle = t("header.conversation_fallback");
  const title =
    (id === current.activeId
      ? current.title
      : current.sessions.find((session) => session.id === id)?.title) ||
    fallbackTitle;
  const fileName = `${title.replace(/[^\w.-]+/g, "-").replace(/^-+|-+$/g, "") || fallbackTitle}.${format}`;
  let destination: string | null = null;
  try {
    destination = await FileDialog.saveFile({
      fileName,
      title: t("header.export_dialog_title"),
      buttonLabel: t("header.export_button"),
      filters: [
        {
          name: format === "md" ? t("header.format_markdown") : t("header.format_web_page"),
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
      model.toast(result.error ?? t("header.export_failed"), undefined, "danger");
      return;
    }
    if (result.text) {
      await Promise.resolve(Clipboard.writeText(result.text)).catch(() => "failed");
      model.toast(t("header.export_copied"));
      return;
    }
  }
  if (!destination) {
    return;
  }
  const raw = model.client.exportSession?.(id, format, destination) ?? "";
  const result = parseJson<{ ok: boolean; path?: string; error?: string }>(raw, {
    ok: false,
    error: t("header.export_unavailable"),
  });
  if (result.ok) {
    model.toast(t("header.exported_to", { path: result.path ?? destination }));
  } else {
    model.toast(result.error ?? t("header.export_failed"), undefined, "danger");
  }
}

const EDITOR_LABELS: Record<string, string> = {
  code: "VS Code",
  cursor: "Cursor",
  windsurf: "Windsurf",
  zed: "Zed",
};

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
        : currentSession()?.title ?? t("header.untitled")
      : t("header.new_conversation");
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
      return t("header.no_project");
    }
    if (current.currentProject.name) {
      return current.currentProject.name;
    }
    if (current.currentProject.cwd) {
      return baseName(current.currentProject.cwd);
    }
    return t("header.no_project");
  };
  const projectCwd = () =>
    snapshot().currentProject.cwd || snapshot().currentProject.root || "";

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
      if (editing()) {
        editing.set(false);
      }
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
    if (!active() || snapshot().running) {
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
      model.toast(t("header.rename_session_failed"), undefined, "danger");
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
        model.toast(t("header.copy_failed"), undefined, "danger");
        return false;
      }
      model.toast(message);
      return true;
    } catch {
      model.toast(t("header.copy_failed"), undefined, "danger");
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
      model.toast(t("header.choose_project_first"), undefined, "danger");
      return;
    }
    if (!model.client.fileAction) {
      model.toast(t("header.editor_unavailable"), undefined, "danger");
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
      model.toast(result.error ?? t("header.open_editor_failed"), undefined, "danger");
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
          ? t("header.context_tokens_of_window", {
              tokens: current.contextTokens,
              window: current.contextWindow,
            })
          : t("header.context_tokens_only", { tokens: current.contextTokens }),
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
    return to || t("header.remote_fallback");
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
        const label = t("header.commit_push_all", { target: to });
        return { action: "commit-push", label, description: label };
      }
      const label = t(
        changes === 1 ? "header.commit_changed_files_one" : "header.commit_changed_files_many",
        { count: changes, branch },
      );
      return { action: "commit", label, description: label };
    }
    if (git.ahead > 0) {
      const label = t(git.ahead === 1 ? "header.push_commits_one" : "header.push_commits_many", {
        count: git.ahead,
        target: to,
      });
      return { action: "push", label, description: label };
    }
    if (git.behind > 0) {
      const label = t(git.behind === 1 ? "header.pull_commits_one" : "header.pull_commits_many", {
        count: git.behind,
        target: to,
      });
      return { action: "pull", label, description: label };
    }
    const prUrl = current.review.status.pr?.url ?? "";
    if (prUrl) {
      return { action: "view-pr", label: prUrl, description: prUrl };
    }
    return null;
  };

  const commitNow = (action: "commit" | "commit-push", cwd: string, message: string) => {
    const committed = parseJson<{ ok?: boolean; error?: string }>(
      model.client.commit?.(cwd, message) ?? "",
      { ok: false },
    );
    if (!committed.ok) {
      model.refresh();
      model.toast(committed.error ?? t("header.commit_failed"), undefined, "danger");
      return;
    }
    if (action === "commit-push") {
      const pushed = parseJson<{ ok?: boolean; error?: string }>(
        model.client.gitAction(cwd, "push"),
        { ok: false },
      );
      model.refresh();
      if (!pushed.ok) {
        model.toast(pushed.error ?? t("header.commit_push_failed"), undefined, "danger");
        return;
      }
      model.toast(t("header.committed_and_pushed"));
      return;
    }
    model.refresh();
    model.toast(t("header.committed"));
  };

  const commitAll = (action: "commit" | "commit-push", description: string) => {
    const cwd = snapshot().cwd || snapshot().currentProject.cwd;
    if (!cwd) {
      model.toast(t("header.choose_project_first"), undefined, "danger");
      return;
    }
    if (!model.client.commit || !model.client.gitFiles) {
      model.toast(t("header.git_commits_unavailable"), undefined, "danger");
      return;
    }
    model.prompt({
      title: t("header.commit_message_title"),
      body: description,
      value: "",
      placeholder: t("header.commit_message_title"),
      confirmLabel: t("header.continue"),
      onConfirm: (value) => {
        const message = value.trim();
        if (!message) {
          model.toast(t("header.commit_message_required"), undefined, "danger");
          return;
        }
        const files = parseJson<{ ok?: boolean; files?: GitFileRow[]; error?: string }>(
          model.client.gitFiles?.(cwd) ?? "",
          { ok: false },
        );
        if (!files.ok) {
          model.toast(files.error ?? t("header.read_changed_files_failed"), undefined, "danger");
          return;
        }
        const list = files.files ?? [];
        const stagedCount = list.filter((file) => file.staged).length;
        if (stagedCount > 0) {
          commitNow(action, cwd, message);
          return;
        }
        const paths = list.map((file) => file.path).filter(Boolean);
        if (paths.length === 0) {
          model.toast(t("header.nothing_to_commit"), undefined, "danger");
          return;
        }
        model.confirm({
          title: t("header.stage_all_title"),
          body: t("header.stage_all_body", { count: paths.length }),
          confirmLabel: t("header.stage_all_confirm"),
          onConfirm: () => {
            if (!model.client.stagePaths) {
              model.toast(t("header.stage_unavailable"), undefined, "danger");
              return;
            }
            const staged = parseJson<{ ok?: boolean; error?: string }>(
              model.client.stagePaths(cwd, paths),
              { ok: false },
            );
            if (!staged.ok) {
              model.toast(staged.error ?? t("header.stage_failed"), undefined, "danger");
              return;
            }
            commitNow(action, cwd, message);
          },
        });
      },
    });
  };

  const confirmPush = () => {
    const current = snapshot();
    const cwd = current.cwd || current.currentProject.cwd;
    if (!cwd) {
      model.toast(t("header.choose_project_first"), undefined, "danger");
      return;
    }
    const branch = current.git.branch ?? "";
    const to = gitTarget();
    model.confirm({
      title: t("header.push_confirm_title"),
      body: t("header.push_confirm_body", { count: current.git.ahead, branch, target: to }),
      confirmLabel: t("header.push_button"),
      onConfirm: () => {
        const result = parseJson<{ ok?: boolean; error?: string }>(
          model.client.gitAction(cwd, "push"),
          { ok: false },
        );
        model.refresh();
        if (result.ok) {
          model.toast(t("header.pushed"));
        } else {
          model.toast(result.error ?? t("header.push_failed"), undefined, "danger");
        }
      },
    });
  };

  const confirmPull = () => {
    const current = snapshot();
    const cwd = current.cwd || current.currentProject.cwd;
    if (!cwd) {
      model.toast(t("header.choose_project_first"), undefined, "danger");
      return;
    }
    const branch = current.git.branch ?? "";
    const to = gitTarget();
    model.confirm({
      title: t("header.pull_confirm_title"),
      body: t("header.pull_confirm_body", { branch, target: to }),
      confirmLabel: t("header.pull_button"),
      onConfirm: () => {
        const result = parseJson<{ ok?: boolean; error?: string }>(
          model.client.gitAction(cwd, "pull"),
          { ok: false },
        );
        model.refresh();
        if (result.ok) {
          model.toast(t("header.pulled"));
        } else {
          model.toast(result.error ?? t("header.pull_failed"), undefined, "danger");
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
        model.toast(t("header.open_pr_failed"), undefined, "danger"),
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
    if (scriptDraft().length >= 30) {
      return;
    }
    scriptDraft.update((rows) => [...rows, blankScript()]);
  };

  const saveScripts = () => {
    const cwd = projectCwd();
    if (!cwd) {
      model.toast(t("header.choose_project_first"), undefined, "danger");
      return;
    }
    if (!model.client.saveProjectScripts) {
      model.toast(t("header.save_scripts_unavailable"), undefined, "danger");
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
      model.toast(result.error ?? t("header.save_scripts_failed"), undefined, "danger");
      return;
    }
    scripts.set(result.items ?? items);
    scriptsOpen.set(false);
    model.toast(t("header.scripts_saved"));
  };

  const runScript = (item: ProjectScriptRow) => {
    closeMenus();
    const cwd = projectCwd();
    if (!cwd) {
      model.toast(t("header.choose_project_first"), undefined, "danger");
      return;
    }
    const current = snapshot();
    const activeRow = current.sessions.find((session) => session.id === current.activeId);
    let sid = activeRow && activeRow.cwd === cwd ? activeRow.id : null;
    if (!sid) {
      const existing = current.sessions.find(
        (session) => !session.archived && session.cwd === cwd,
      );
      sid = existing?.id ?? null;
    }
    if (!sid) {
      if (!model.client.createSession) {
        model.toast(t("header.open_conversation_for_script"), undefined, "danger");
        return;
      }
      const created = parseJson<{ ok?: boolean; id?: string; error?: string }>(
        model.client.createSession(cwd),
        { ok: false },
      );
      if (!created.ok || !created.id) {
        model.toast(
          created.error ?? t("header.open_conversation_for_script"),
          undefined,
          "danger",
        );
        return;
      }
      sid = created.id;
      model.refresh();
    }
    if (model.activeId() !== sid) {
      model.client.select(sid);
      model.refresh();
    }
    if (!sid || model.activeId() !== sid) {
      model.toast(t("header.open_conversation_for_script"), undefined, "danger");
      return;
    }
    model.runInTerminal(item.command, item.name);
  };

  const terminalShortcut = () => prettyShortcut(model.shortcut("terminal")) || "";
  const editorLabel = () => {
    const name = EDITOR_LABELS[editorId()];
    return name ? t("header.open_in_editor_named", { editor: name }) : t("header.open_in_editor");
  };

  return (
    <View testID="main-header" class="flex w-full shrink-0 flex-col">
      <View
        class={`flex w-full min-w-0 flex-row items-center gap-2 border-b border-border bg-background px-3 ${
          compactUi() ? "py-2" : "py-2"
        }`}
      >
        <If when={narrowTerminal() || model.sidebarHidden()}>
          <IconButton
            icon="menu"
            terminalGlyph="≡"
            label={narrowTerminal() ? t("header.open_navigation") : t("header.show_sidebar")}
            tooltipPlacement="bottom"
            tooltipAlign="start"
            onPress={() => {
              if (narrowTerminal()) {
                model.paletteOpen.set(true);
                return;
              }
              model.setSidebarHidden(false);
            }}
          />
        </If>
        <View class="flex min-w-0 flex-1 flex-row items-center gap-2">
          <Text
            testID="header-crumb"
            class="shrink-0 font-mono text-meta text-muted-foreground"
          >
            {projectName()}
          </Text>
          <If when={!editing()}>
            <View
              role="button"
              focusable={active() && !snapshot().running}
              accessibilityLabel={t("header.rename_session")}
              onPress={startEdit}
              class={`min-w-0 truncate ${
                active() && !snapshot().running ? "cursor-text hover:bg-secondary" : ""
              } p-1`}
            >
              <Text
                testID="active-title"
                class={`min-w-0 truncate font-mono text-body font-bold ${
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
              accessibilityLabel={t("header.session_title")}
              autoFocus
              selectTextOnFocus
              autoCorrect={false}
              submitBehavior="submit"
              class="h-7 min-w-menu max-w-compact flex-1"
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
            <WithTooltip label={t("header.session_menu")} placement="bottom" align="end">
              <PopoverTrigger
                label={null}
                accessibilityLabel={t("header.session_menu")}
                disabled={!active()}
                class={
                  platform.idiom === "terminal"
                    ? "flex h-7 items-center px-2 hover:bg-secondary"
                    : "flex h-8 w-8 items-center justify-center hover:bg-secondary"
                }
              >
                <If when={platform.idiom === "terminal"}>
                  <Text class="font-mono text-meta text-muted-foreground">{`[${t("header.session")} ▾]`}</Text>
                </If>
                <If when={platform.idiom !== "terminal"}>
                  <PixelIcon name="more-vertical" size="sm" tone="muted" />
                </If>
              </PopoverTrigger>
            </WithTooltip>
            <PopoverContent contentClass="min-w-65 p-0">
              <MenuPanel>
                <If when={contextUsage().length > 0}>
                  <MenuRow label={contextUsage()} icon="cpu" disabled />
                  <Divider />
                </If>
                <MenuRow
                  label={t("header.undo_changes")}
                  icon="undo"
                  disabled={!active() || snapshot().running}
                  onPress={() => {
                    closeMenus();
                    model.undoAllChanges();
                  }}
                />
                <MenuRow
                  label={t("header.rewind_to_earlier")}
                  icon="arrow-left-box"
                  disabled={!active() || snapshot().running}
                  onPress={() => {
                    closeMenus();
                    model.requestLatestRewind();
                  }}
                />
                <MenuRow
                  label={t("header.look_inside_context")}
                  icon="file-text"
                  disabled={!active()}
                  onPress={() => {
                    closeMenus();
                    model.openDrawer("context", null);
                  }}
                />
                <MenuRow
                  label={t("header.copy_last_reply")}
                  icon="copy"
                  disabled={!active() || lastAssistantText().length === 0}
                  onPress={() => {
                    closeMenus();
                    model.copyLastReply();
                  }}
                />
                <MenuRow
                  label={t("header.copy_working_directory")}
                  icon="folder"
                  disabled={snapshot().cwd.length === 0}
                  onPress={() => {
                    closeMenus();
                    void copyText(snapshot().cwd, t("header.working_directory_copied"));
                  }}
                />
                <Divider />
                <MenuRow
                  label={t("header.rename")}
                  icon="pencil"
                  disabled={!active() || snapshot().running}
                  onPress={() => {
                    closeMenus();
                    startEdit();
                  }}
                />
                <MenuRow
                  label={currentSession()?.pinned ? t("header.unpin") : t("header.pin_to_top")}
                  icon="bookmark"
                  disabled={!active() || snapshot().running}
                  onPress={() => {
                    const id = model.activeId();
                    closeMenus();
                    if (id) {
                      model.pinSession(id, !(currentSession()?.pinned ?? false));
                    }
                  }}
                />
                <MenuRow
                  label={currentSession()?.archived ? t("header.unarchive") : t("header.archive")}
                  icon="archive"
                  disabled={!active() || snapshot().running}
                  onPress={() => {
                    const id = model.activeId();
                    closeMenus();
                    if (id) {
                      model.archiveSession(id, !(currentSession()?.archived ?? false));
                    }
                  }}
                />
                <MenuRow
                  label={t("header.export_as_markdown")}
                  icon="download"
                  disabled={!active()}
                  onPress={() => {
                    closeMenus();
                    void exportSessionFile(model, "md");
                  }}
                />
                <MenuRow
                  label={t("header.export_as_web_page")}
                  icon="download"
                  disabled={!active()}
                  onPress={() => {
                    closeMenus();
                    void exportSessionFile(model, "html");
                  }}
                />
                <Divider />
                <MenuRow
                  label={t("header.delete")}
                  icon="trash"
                  danger
                  disabled={!active() || snapshot().running}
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
            <WithTooltip label={t("header.workspace_menu")} placement="bottom" align="end">
              <PopoverTrigger
                label={null}
                accessibilityLabel={t("header.workspace_menu")}
                disabled={!snapshot().cwd && !active()}
                class={
                  platform.idiom === "terminal"
                    ? "flex h-7 items-center px-2 hover:bg-secondary"
                    : "flex h-8 w-8 items-center justify-center hover:bg-secondary"
                }
              >
                <If when={platform.idiom === "terminal"}>
                  <Text class="font-mono text-meta text-muted-foreground">{`[${t("header.workspace")} ▾]`}</Text>
                </If>
                <If when={platform.idiom !== "terminal"}>
                  <PixelIcon name="folder" size="sm" tone="muted" />
                </If>
              </PopoverTrigger>
            </WithTooltip>
            <PopoverContent contentClass="min-w-65 p-0">
              <If when={workspaceView() === "scripts"}>
                <MenuPanel>
                  {scripts().map((item) => (
                    <MenuRow
                      label={item.name || item.command || t("header.run_script")}
                      icon="terminal"
                      onPress={() => runScript(item)}
                    />
                  ))}
                  <If when={scripts().length > 0}>
                    <Divider />
                  </If>
                  <MenuRow
                    label={
                      scripts().length > 0 ? t("header.edit_scripts") : t("header.add_script")
                    }
                    icon={scripts().length > 0 ? "pencil" : "plus"}
                    onPress={openScriptEditor}
                  />
                </MenuPanel>
              </If>
              <If when={workspaceView() !== "scripts"}>
                <MenuPanel>
                  <MenuRow
                    label={t("header.files")}
                    icon="folder"
                    hint={prettyShortcut(model.shortcut("files"))}
                    onPress={() => {
                      closeMenus();
                      model.openDrawer("files");
                    }}
                  />
                  <If when={active()}>
                    <MenuRow
                      label={t("header.changes")}
                      icon="pencil"
                      hint={(() => {
                        const checkpoint = snapshot().checkpoints.find((item) => item.current);
                        return checkpoint && checkpoint.fileCount > 0
                          ? t(
                              checkpoint.fileCount === 1
                                ? "header.file_count_one"
                                : "header.file_count_many",
                              { count: checkpoint.fileCount },
                            )
                          : "";
                      })()}
                      onPress={() => {
                        closeMenus();
                        model.openDrawer("changes");
                      }}
                    />
                  </If>
                  <MenuRow
                    label={
                      model.terminalOpen() ? t("header.hide_terminal") : t("header.terminal")
                    }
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
                      label={t("header.git_actions")}
                      icon="git-branch"
                      hint={snapshot().git.branch ?? ""}
                      onPress={() => {
                        closeMenus();
                        model.openDrawer("git");
                      }}
                    />
                    <MenuRow
                      label={t("drawer.git.create_pr")}
                      icon="git-branch"
                      onPress={() => {
                        closeMenus();
                        createPullRequest(
                          model,
                          snapshot().cwd ||
                            snapshot().currentProject.cwd ||
                            snapshot().git.root ||
                            "",
                        );
                      }}
                    />
                  </If>
                  <If when={projectCwd().length > 0}>
                    <Divider />
                    <MenuRow
                      label={t("header.project_scripts_menu")}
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
            terminalGlyph={`[${t("header.panel")}]`}
            label={
              model.drawer() !== null
                ? t("header.hide_side_panel")
                : t("header.show_side_panel")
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
        <DialogContent showCloseButton={false} class="w-dialog-wide max-w-dialog-wide">
          <DialogHeader>
            <DialogTitle text={t("header.project_scripts_title")} />
            <DialogDescription text={t("header.scripts_description")} />
          </DialogHeader>
          <DialogBody size="lg" gutter accessibilityLabel={t("header.project_scripts_title")}>
            <View class="flex w-full min-w-0 flex-col gap-2">
              {scriptDraft().map((item, index) => (
                <View class="flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border border-border bg-background p-2">
                  <Input
                    value={item.name}
                    placeholder={t("header.script_name_placeholder")}
                    accessibilityLabel={t("header.script_name_placeholder")}
                    autoCorrect={false}
                    class="h-8 min-w-38 flex-1"
                    onChange={(event) => updateDraft(index, { name: event.value })}
                  />
                  <Input
                    value={item.command}
                    placeholder="npm run dev"
                    accessibilityLabel="npm run dev"
                    autoCorrect={false}
                    class="h-8 min-w-45 flex-2 font-mono"
                    onChange={(event) => updateDraft(index, { command: event.value })}
                  />
                  <Checkbox
                    checked={item.setup}
                    label={t("header.run_in_worktrees")}
                    onCheckedChange={(event) => updateDraft(index, { setup: event.checked })}
                  />
                  <IconButton
                    icon="close"
                    terminalGlyph="×"
                    label={t("header.remove")}
                    onPress={() => removeDraftRow(index)}
                  />
                </View>
              ))}
              <View class="flex w-full flex-row">
                <Button
                  label={t("header.add_a_script")}
                  icon="plus"
                  variant="outline"
                  size="xs"
                  disabled={scriptDraft().length >= 30}
                  onPress={addDraftRow}
                />
              </View>
            </View>
          </DialogBody>
          <DialogFooter>
            <Button
              label={t("header.cancel")}
              icon="close"
              variant="ghost"
              size="sm"
              onPress={() => scriptsOpen.set(false)}
            />
            <Button label={t("header.save")} size="sm" onPress={saveScripts} icon="save" />
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </View>
  );
}

export function FindBar(props: { model: AppModel }) {
  const model = props.model;
  const matches = () =>
    findMatches(model.state(), model.outputs(), model.findQuery());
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
  effect(() => {
    if (!model.findOpen()) {
      return;
    }
    const unbinds = [
      keymap.bind(
        "mod+g",
        () => {
          step(1);
        },
        { when: "always" },
      ),
      keymap.bind(
        "mod+shift+g",
        () => {
          step(-1);
        },
        { when: "always" },
      ),
    ];
    cleanup(() => {
      for (const unbind of unbinds) {
        unbind();
      }
    });
  });
  return (
    <View testID="find-bar" class="flex w-full shrink-0 flex-row items-center gap-2 border-b border-border bg-card px-3 py-2">
      <Input
        value={model.findQuery()}
        placeholder={t("header.find_in_conversation")}
        accessibilityLabel={t("header.find_in_conversation")}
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
      <Text class="shrink-0 font-mono text-meta text-muted-foreground">
        {count() === 0
          ? model.findQuery().trim().length > 0
            ? t("header.find_no_matches")
            : ""
          : t("header.find_position", { current: currentIndex() + 1, total: count() })}
      </Text>
      <IconButton
        icon="chevron-up"
        terminalGlyph="↑"
        label={t("header.previous_match")}
        tooltipPlacement="bottom"
        tooltipAlign="end"
        disabled={count() === 0}
        onPress={() => step(-1)}
      />
      <IconButton
        icon="chevron-down"
        terminalGlyph="↓"
        label={t("header.next_match")}
        tooltipPlacement="bottom"
        tooltipAlign="end"
        disabled={count() === 0}
        onPress={() => step(1)}
      />
      <IconButton
        icon="close"
        terminalGlyph="×"
        label={t("header.close_find")}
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

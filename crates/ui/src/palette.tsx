import { effect, keymap, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogHeader,
  DialogTitle,
  Input,
  PixelIcon,
} from "nsh-glyph";
import type { AppModel, DrawerKind, SettingsPageId } from "./app-model";
import { exportSessionFile } from "./header";
import { formatTime } from "./ui-kit";
import type {
  SearchHitRow,
  SearchResultsRow,
  SessionRow,
  UserCommandRow,
} from "./workspace-types";
import { parseJson } from "./workspace-state";
import {
  BUILTIN_COMMANDS,
  BUILTIN_MESSAGE_COMMANDS,
  expandMessageCommand,
  type MessageCommand,
} from "./commands";
import { prettyShortcut, SHORTCUT_ACTIONS } from "./shortcuts";

interface PaletteItem {
  id: string;
  group: string;
  label: string;
  detail?: string;
  hint?: string;
  icon?: string;
  run: () => void;
}

function allSessions(model: AppModel): SessionRow[] {
  const snapshot = model.state();
  const seen = new Set<string>();
  const rows: SessionRow[] = [];
  for (const project of snapshot.projects) {
    for (const session of project.sessions) {
      if (!seen.has(session.id)) {
        seen.add(session.id);
        rows.push(session);
      }
    }
  }
  for (const session of snapshot.sessions) {
    if (!seen.has(session.id)) {
      seen.add(session.id);
      rows.push(session);
    }
  }
  return rows.sort((left, right) => right.updatedAt.localeCompare(left.updatedAt));
}

function projectNameFor(model: AppModel, sessionId: string): string {
  for (const project of model.state().projects) {
    if (project.sessions.some((session) => session.id === sessionId)) {
      return project.name;
    }
  }
  return "";
}

export function QuickSwitcher(props: { model: AppModel }) {
  const model = props.model;
  const query = signal("");
  const selected = signal(0);
  const searchResults = signal<SearchResultsRow | null>(null);
  const searching = signal(false);
  const dynamicCommands = signal<MessageCommand[]>([]);
  let lastCommandsKey = "";

  const close = () => {
    model.paletteOpen.set(false);
    query.set("");
    selected.set(0);
  };

  effect(() => {
    if (!model.paletteOpen()) {
      return;
    }
    if (query().trim().length === 0) {
      searchResults.set(null);
      searching.set(false);
      return;
    }
    const pending = query().trim();
    searching.set(true);
    const timer = setTimeout(() => {
      if (query().trim() !== pending) {
        return;
      }
      if (!model.client.searchSessions) {
        searching.set(false);
        return;
      }
      const raw = model.client.searchSessions(pending);
      searchResults.set(parseJson<SearchResultsRow | null>(raw, null));
      searching.set(false);
    }, 160);
    return () => clearTimeout(timer);
  });

  const selectHit = (hit: SearchHitRow) => {
    const targetArchived = hit.archived === true;
    if (targetArchived !== model.state().archivedView) {
      if (model.client.setArchivedView(targetArchived)) {
        model.refresh();
      }
    }
    model.selectSession(hit.id);
  };

  const openDrawer = (kind: DrawerKind, label: string): PaletteItem => ({
    id: `drawer:${kind}`,
    group: t("palette.groups.side_panel"),
    label,
    detail: t("palette.drawers.open_detail"),
    icon: "layout",
    run: () => model.openDrawer(kind, null),
  });

  const openSettings = (page: SettingsPageId, label: string): PaletteItem => ({
    id: `settings:${page}`,
    group: t("palette.groups.settings"),
    label,
    detail: t("palette.settings.open_detail"),
    icon: "settings-2",
    run: () => model.openSettings(page),
  });

  const slashCommand = (command: string, label: string, run: () => void): PaletteItem => ({
    id: `cmd:${command}`,
    group: t("palette.groups.commands"),
    label: `/${command} · ${label}`,
    hint: "Enter",
    run,
  });

  effect(() => {
    if (!model.paletteOpen()) {
      return;
    }
    const current = model.state();
    const key = `${current.cwd}|${current.skills
      .map((skill) => `${skill.path}:${skill.description}:${skill.content?.length ?? 0}`)
      .join("|")}`;
    if (key === lastCommandsKey) {
      return;
    }
    lastCommandsKey = key;
    let parsed: UserCommandRow[] = [];
    const raw = model.client.getCommands?.(current.cwd);
    if (raw) {
      const result = parseJson<{ ok: boolean; commands?: UserCommandRow[] }>(raw, {
        ok: false,
      });
      parsed = result.ok && Array.isArray(result.commands) ? result.commands : [];
    }
    const seen: Record<string, true> = {};
    const list: MessageCommand[] = [];
    const add = (name: string, description: string, body: string, kind: string) => {
      const normalized = name.replace(/^\//, "").trim().toLowerCase();
      if (!normalized || seen[normalized]) {
        return;
      }
      seen[normalized] = true;
      list.push({ name: normalized, description, body, kind });
    };
    for (const command of parsed) {
      add(command.name, command.description, command.body, command.kind || "command");
    }
    for (const command of BUILTIN_MESSAGE_COMMANDS) {
      add(command.name, command.description, command.body, "message");
    }
    for (const skill of current.skills) {
      add(skill.name, skill.description || t("palette.skill_default_description"), skill.content ?? "", "skill");
    }
    dynamicCommands.set(list);
  });

  const executeBuiltin = (name: string) => {
    const current = model.state();
    const id = current.activeId;
    switch (name) {
      case "/new":
        model.newChat();
        return;
      case "/model":
        model.openComposerPanel("model");
        return;
      case "/effort":
        model.openComposerPanel("effort");
        return;
      case "/diff":
        model.openDrawer("changes", null);
        return;
      case "/undo":
        model.undoAllChanges();
        return;
      case "/rewind":
        model.requestLatestRewind();
        return;
      case "/context":
        model.openDrawer("context", null);
        return;
      case "/rename":
        if (id) {
          model.prompt({
            title: t("palette.rename.title"),
            body: t("palette.rename.body"),
            value: current.title,
            placeholder: t("palette.rename.placeholder"),
            confirmLabel: t("palette.rename.confirm"),
            onConfirm: (value) => {
              model.renameSession(id, value.trim());
            },
          });
        }
        return;
      case "/export":
        model.exportActive("html");
        return;
      case "/copy":
        model.copyLastReply();
        return;
      case "/pin": {
        if (id) {
          const row = current.sessions.find((session) => session.id === id);
          model.pinSession(id, !(row?.pinned ?? false));
        }
        return;
      }
      case "/archive":
        if (id) {
          model.archiveSession(id, true);
        }
        return;
      case "/mcp":
        model.openSettings("mcp");
        return;
      case "/skills":
        model.openSettings("skills");
        return;
      case "/login":
        model.openSettings("models");
        return;
      case "/settings":
        model.openSettings("general");
        return;
      case "/help":
        model.openHelp();
        return;
      default:
        model.openHelp();
    }
  };

  const items = (): PaletteItem[] => {
    const snapshot = model.state();
    const q = query().trim().toLowerCase();
    const matches = (text: string) => !q || text.toLowerCase().includes(q);

    const result: PaletteItem[] = [];
    const sessions = allSessions(model).slice(0, 40);
    for (const session of sessions) {
      const project = projectNameFor(model, session.id);
      const detail = [project || t("palette.item.no_project"), formatTime(session.updatedAt)].filter(Boolean).join(" · ");
      if (matches(`${session.title} ${session.model} ${detail}`)) {
        result.push({
          id: `session:${session.id}`,
          group: t("palette.groups.sessions"),
          label: session.title || t("palette.item.untitled"),
          detail,
          icon: session.running ? "clock" : "message-text",
          run: () => model.selectSession(session.id),
        });
      }
    }
    for (const project of snapshot.projects.slice(0, 20)) {
      if (!project.exists) {
        continue;
      }
      if (matches(`${project.name} ${project.cwd}`)) {
        result.push({
          id: `project:${project.cwd}`,
          group: t("palette.groups.projects"),
          label: project.name || project.cwd,
          detail: t(
            project.sessions.length === 1
              ? "palette.projects.detail_one"
              : "palette.projects.detail_many",
            { cwd: project.cwd, count: project.sessions.length },
          ),
          icon: "folder",
          run: () => model.newChat(project.cwd),
        });
      }
    }

    const actions: PaletteItem[] = [
      {
        id: "action:filter",
        group: t("palette.groups.actions"),
        label: t("palette.actions.filter_sessions.label"),
        detail: t("palette.actions.filter_sessions.detail"),
        icon: "search",
        run: () => model.sidebarFilterOpen.set(true),
      },
      {
        id: "action:new",
        group: t("palette.groups.actions"),
        label: t("palette.actions.new_conversation.label"),
        detail: t("palette.actions.new_conversation.detail"),
        icon: "plus-box",
        hint: prettyShortcut(model.shortcut("new")),
        run: () => model.newChat(),
      },
      {
        id: "action:archived",
        group: t("palette.groups.actions"),
        label: snapshot.archivedView
          ? t("palette.actions.active_conversations.label")
          : t("palette.actions.archived_conversations.label"),
        detail: snapshot.archivedView
          ? t("palette.actions.active_conversations.detail")
          : t("palette.actions.archived_conversations.detail"),
        icon: "archive",
        run: () => {
          const next = !model.state().archivedView;
          if (model.client.setArchivedView(next)) {
            model.refresh();
          }
        },
      },
      {
        id: "action:add_project",
        group: t("palette.groups.actions"),
        label: t("palette.actions.add_project.label"),
        detail: t("palette.actions.add_project.detail"),
        icon: "folder",
        run: () =>
          model.prompt({
            title: t("sidebar.add_project_title"),
            body: t("sidebar.add_project_body"),
            placeholder: t("sidebar.add_project_placeholder"),
            confirmLabel: t("sidebar.add_project"),
            onConfirm: (value) => {
              void model.addProject(value);
            },
          }),
      },
      {
        id: "action:settings",
        group: t("palette.groups.actions"),
        label: t("palette.actions.settings.label"),
        detail: t("palette.actions.settings.detail"),
        icon: "settings-2",
        hint: prettyShortcut(model.shortcut("settings")),
        run: () => model.openSettings(),
      },
      {
        id: "action:terminal",
        group: t("palette.groups.actions"),
        label: t("palette.actions.terminal.label"),
        detail: t("palette.actions.terminal.detail"),
        icon: "terminal",
        hint: prettyShortcut(model.shortcut("terminal")),
        run: () => model.terminalOpen.update((open) => !open),
      },
      {
        id: "action:panel",
        group: t("palette.groups.actions"),
        label: t("palette.actions.panel.label"),
        detail: t("palette.actions.panel.detail"),
        icon: "layout",
        hint: prettyShortcut(model.shortcut("panel")),
        run: () => model.toggleDrawer(),
      },
      {
        id: "action:sidebar",
        group: t("palette.groups.actions"),
        label: t("palette.actions.sidebar.label"),
        icon: "menu",
        hint: prettyShortcut(model.shortcut("sidebar")),
        run: () => model.toggleSidebar(),
      },
    ];
    for (const action of actions) {
      if (matches(`${action.label} ${action.detail ?? ""}`)) {
        result.push(action);
      }
    }

    const commands: PaletteItem[] = BUILTIN_COMMANDS.map((command) => ({
      id: `cmd:${command.name}`,
      group: t("palette.groups.commands"),
      label: `${command.name} · ${command.description}`,
      hint: "Enter",
      run: () => executeBuiltin(command.name),
    }));
    for (const item of commands) {
      if (matches(item.label)) {
        result.push(item);
      }
    }
    const serverCommands: PaletteItem[] = dynamicCommands().map((command) => ({
      id: `server-cmd:${command.name}`,
      group: t("palette.groups.commands"),
      label: `/${command.name} · ${command.description}`,
      hint: "Enter",
      icon: command.kind === "skill" ? "sparkles" : "terminal",
      run: () => {
        model.draft.set(`/${command.name} `);
        model.focusComposer();
      },
    }));
    for (const item of serverCommands) {
      if (matches(item.label)) {
        result.push(item);
      }
    }

    const panels: PaletteItem[] = [
      openDrawer("changes", t("palette.drawers.changes")),
      openDrawer("files", t("palette.drawers.files")),
      openDrawer("git", t("palette.drawers.git")),
      openDrawer("preview", t("palette.drawers.preview")),
      openDrawer("activity", t("palette.drawers.activity")),
      openDrawer("context", t("palette.drawers.context")),
    ];
    for (const item of panels) {
      if (matches(`${item.label} ${item.detail ?? ""}`)) {
        result.push(item);
      }
    }

    const settings: PaletteItem[] = [
      openSettings("general", t("palette.settings.pages.general")),
      openSettings("appearance", t("palette.settings.pages.appearance")),
      openSettings("shortcuts", t("palette.settings.pages.shortcuts")),
      openSettings("models", t("palette.settings.pages.models")),
      openSettings("context", t("palette.settings.pages.context")),
      openSettings("mcp", t("palette.settings.pages.mcp")),
      openSettings("skills", t("palette.settings.pages.skills")),
      openSettings("usage", t("palette.settings.pages.usage")),
      openSettings("workspaces", t("palette.settings.pages.workspaces")),
      openSettings("trash", t("palette.settings.pages.trash")),
      openSettings("about", t("palette.settings.pages.about")),
    ];
    for (const item of settings) {
      if (matches(`${item.label} ${item.detail ?? ""}`)) {
        result.push(item);
      }
    }
    const help: PaletteItem = {
      id: "action:help",
      group: t("palette.groups.actions"),
      label: t("palette.help.label"),
      detail: t("palette.help.detail"),
      icon: "help",
      hint: prettyShortcut("mod+/"),
      run: () => model.openHelp(),
    };
    if (matches(`${help.label} ${help.detail ?? ""}`)) {
      result.push(help);
    }

    const hits: SearchHitRow[] = searchResults()?.hits ?? [];
    if (q) {
      for (const hit of hits.slice(0, 30)) {
        if (result.some((item) => item.id === `session:${hit.id}`)) {
          continue;
        }
        result.push({
          id: `hit:${hit.id}`,
          group: t("palette.groups.search_results"),
          label: hit.title || t("palette.item.untitled"),
          detail: hit.line || hit.project,
          icon: "search",
          run: () => selectHit(hit),
        });
      }
    }

    return result;
  };

  const flatItems = () => items();

  const runItem = (item: PaletteItem | undefined) => {
    if (!item) {
      return;
    }
    close();
    item.run();
  };

  const moveSelection = (delta: number) => {
    const list = flatItems();
    if (list.length === 0) {
      return;
    }
    selected.set((Math.min(selected(), list.length - 1) + delta + list.length) % list.length);
  };

  effect(() => {
    if (!model.paletteOpen()) {
      selected.set(0);
      return;
    }
    const unbinds: (() => void)[] = [];
    unbinds.push(
      keymap.bind(
        "escape",
        () => {
          close();
        },
        { when: "always" },
      ),
    );
    unbinds.push(
      keymap.bind(
        "enter",
        () => {
          runItem(flatItems()[selected()]);
        },
        { when: "always" },
      ),
    );
    unbinds.push(
      keymap.bind(
        "up",
        () => {
          moveSelection(-1);
        },
        { when: "always" },
      ),
    );
    unbinds.push(
      keymap.bind(
        "down",
        () => {
          moveSelection(1);
        },
        { when: "always" },
      ),
    );
    return () => {
      for (const unbind of unbinds) {
        unbind();
      }
    };
  });

  const grouped = () => {
    const groups: { name: string; items: { item: PaletteItem; index: number }[] }[] = [];
    const list = flatItems();
    list.forEach((item, index) => {
      let group = groups.find((existing) => existing.name === item.group);
      if (!group) {
        group = { name: item.group, items: [] };
        groups.push(group);
      }
      group.items.push({ item, index });
    });
    return groups;
  };

  return (
    <Dialog
      open={model.paletteOpen()}
      onOpenChange={({ open }) => {
        if (!open) {
          close();
        }
      }}
    >
      <DialogContent showCloseButton={false} class="max-w-[600px]">
        <DialogHeader>
          <DialogTitle text={t("palette.title")} />
        </DialogHeader>
        <View class="flex w-full min-w-0 flex-col gap-2 p-2">
          <Input
            value={query()}
            placeholder={t("palette.placeholder")}
            accessibilityLabel={t("palette.title")}
            autoFocus
            autoCorrect={false}
            class="h-9 w-full"
            onChange={(event) => {
              query.set(event.value);
              selected.set(0);
            }}
          />
          <DialogBody size="lg" gutter={false} accessibilityLabel={t("palette.results_accessibility")}>
              <View class="flex w-full min-w-0 flex-col">
              <If when={flatItems().length === 0}>
                <Text class="px-2 py-3 font-mono text-xs text-muted-foreground">
                  {searching() ? t("palette.searching") : t("palette.empty")}
                </Text>
              </If>
              {grouped().map((group) => (
                <View class="flex w-full min-w-0 flex-col">
                  <Text class="px-2 pb-1 pt-2 font-mono text-[11px] font-bold text-muted-foreground">
                    {group.name.toUpperCase()}
                  </Text>
                  {group.items.map(({ item, index }) => (
                    <View
                      role="button"
                      accessibilityLabel={item.label}
                      accessibilityState={{ selected: index === selected() }}
                      onPress={() => runItem(item)}
                      class={`flex min-h-8 w-full min-w-0 cursor-pointer flex-row items-center gap-2 border-l-2 px-2 py-1.5 ${
                        index === selected()
                          ? "border-l-primary bg-secondary"
                          : "border-l-transparent hover:bg-secondary"
                      }`}
                    >
                      <If when={(item.icon ?? "").length > 0}>
                        <PixelIcon name={item.icon ?? ""} size="sm" tone="muted" />
                      </If>
                      <View class="flex min-w-0 flex-1 flex-col">
                        <Text
                          class={`min-w-0 truncate font-mono text-xs text-foreground ${
                            index === selected() ? "font-bold" : ""
                          }`}
                        >
                          {item.label}
                        </Text>
                        <If when={(item.detail ?? "").length > 0}>
                          <Text class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
                            {item.detail ?? ""}
                          </Text>
                        </If>
                      </View>
                      <If when={(item.hint ?? "").length > 0}>
                        <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
                          {item.hint ?? ""}
                        </Text>
                      </If>
                    </View>
                  ))}
                </View>
              ))}
              </View>
          </DialogBody>
          <View class="flex w-full flex-row items-center gap-2 px-1 pb-1">
            <Text class="min-w-0 flex-1 font-mono text-[11px] text-muted-foreground">
              {t("palette.footer_hint")}
            </Text>
            <If when={searching()}>
              <Text class="font-mono text-[11px] text-muted-foreground">
                {t("palette.searching")}
              </Text>
            </If>
          </View>
        </View>
      </DialogContent>
    </Dialog>
  );
}

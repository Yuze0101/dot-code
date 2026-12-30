import { keymap } from "nsh";
import { ToneCommandDialog, type ToneCommandItem } from "nsh-tone";
import { DEFAULT_TOOL_MODES, effortLevels, modelLabel } from "../model/models";
import { SLASH_COMMANDS } from "../model/slashCommands";
import { models } from "../store/catalog";
import {
  activeSessionId,
  archiveSession,
  clearActiveContext,
  handleSlashCommand,
  newSession,
  openSession,
  refreshSessions,
  sessionEffort,
  sessionModel,
  sessionTool,
  sessionTools,
  sessions,
  setActiveEffort,
  setActiveModel,
  setActiveTool,
} from "../store/session";
import { requestDeleteSession } from "./DeleteConfirm";
import { openAddProjectDialog } from "../store/projects";
import { toggleTheme } from "../store/settings";
import {
  input,
  paletteOpen,
  panelOpen,
  setPaletteOpen,
  showArchived,
  togglePanel,
  toggleSettings,
} from "../store/ui";

function buildItems(): ToneCommandItem[] {
  const items: ToneCommandItem[] = [
    {
      id: "new-thread",
      label: "New thread",
      group: "Thread",
      icon: "plus",
      shortcut: keymap.label("mod+n"),
      keywords: ["session", "create"],
      onSelect: () => void newSession(),
    },
    {
      id: "add-project",
      label: "Add project",
      group: "Project",
      icon: "folder",
      keywords: ["folder", "workspace", "directory"],
      onSelect: openAddProjectDialog,
    },
    {
      id: "toggle-changes",
      label: panelOpen() ? "Hide inspector" : "Show inspector",
      group: "View",
      icon: "layers",
      shortcut: keymap.label("mod+b"),
      onSelect: togglePanel,
    },
    {
      id: "toggle-theme",
      label: "Toggle light / dark",
      group: "View",
      icon: "sun-moon",
      shortcut: keymap.label("mod+shift+l"),
      onSelect: toggleTheme,
    },
    {
      id: "toggle-archived",
      label: "Show archived threads",
      group: "View",
      icon: "archive",
      checked: showArchived(),
      onSelect: () => showArchived.set(!showArchived()),
    },
    {
      id: "settings",
      label: "Settings",
      group: "View",
      icon: "settings",
      keywords: ["preferences", "theme", "appearance"],
      onSelect: toggleSettings,
    },
    {
      id: "refresh",
      label: "Refresh threads",
      group: "Thread",
      icon: "refresh-cw",
      onSelect: () => void refreshSessions(),
    },
  ];

  const id = activeSessionId();
  if (id) {
    const archived = sessions().find((item) => item.id === id)?.archived ?? false;
    items.push({
      id: "archive-thread",
      label: archived ? "Unarchive current thread" : "Archive current thread",
      group: "Thread",
      icon: "archive",
      onSelect: () => void archiveSession(id, !archived),
    });
    items.push({
      id: "clear-context",
      label: "Clear context",
      group: "Thread",
      icon: "sliders-horizontal",
      onSelect: () => void clearActiveContext(),
    });
    items.push({
      id: "delete-thread",
      label: "Delete current thread",
      group: "Thread",
      icon: "trash",
      keywords: ["remove"],
      onSelect: () => requestDeleteSession(id),
    });
  }

  items.push({
    id: "model-default",
    label: "Default model",
    group: "Model",
    icon: "cpu",
    checked: !sessionModel(),
    onSelect: () => void setActiveModel(null),
  });
  for (const model of models()) {
    items.push({
      id: "model-" + model.id,
      label: modelLabel(model),
      hint: [model.provider, model.context_window ? "ctx " + model.context_window : null]
        .filter(Boolean)
        .join(" · ") || undefined,
      group: "Model",
      icon: "cpu",
      keywords: [model.id],
      checked: sessionModel() === model.id,
      onSelect: () => void setActiveModel(model.id),
    });
  }

  items.push({
    id: "effort-default",
    label: "Default effort",
    group: "Effort",
    icon: "zap",
    checked: !sessionEffort(),
    onSelect: () => void setActiveEffort(null),
  });
  for (const level of effortLevels(models(), sessionModel())) {
    items.push({
      id: "effort-" + level,
      label: level,
      group: "Effort",
      icon: "zap",
      checked: sessionEffort() === level,
      onSelect: () => void setActiveEffort(level),
    });
  }
  const tools = sessionTools().length > 0 ? sessionTools() : [...DEFAULT_TOOL_MODES];
  for (const tool of tools) {
    items.push({
      id: "tool-" + tool,
      label: tool,
      group: "Code mode",
      icon: "terminal",
      checked: sessionTool() === tool,
      onSelect: () => void setActiveTool(tool),
    });
  }
  for (const spec of SLASH_COMMANDS) {
    items.push({
      id: "slash-" + spec.name,
      label: "/" + spec.name,
      hint: spec.description,
      group: "Commands",
      icon: "terminal",
      keywords: [...spec.aliases, spec.usage, spec.description],
      onSelect: () => {
        if (spec.takesArg || spec.usage.includes("[")) {
          input.set("/" + spec.name + " ");
        } else {
          void handleSlashCommand("/" + spec.name);
        }
      },
    });
  }
  for (const thread of sessions()) {
    items.push({
      id: "thread-" + thread.id,
      label: thread.title || "Untitled thread",
      group: "Threads",
      icon: thread.archived ? "archive" : "message-square",
      hint: thread.archived ? "Archived" : undefined,
      keywords: [thread.cwd, thread.id, thread.name ?? ""],
      checked: thread.id === activeSessionId(),
      onSelect: () => void openSession(thread.id),
    });
  }
  return items;
}

/** Global search palette for threads, commands, models and efforts (Cmd/Ctrl+K). */
export function Palette() {
  return (
    <ToneCommandDialog
      testID="command-palette"
      open={paletteOpen()}
      onOpenChange={({ open }) => setPaletteOpen(open)}
      items={buildItems()}
      placeholder="Search threads, commands, models…"
      accessibilityLabel="Global search"
      emptyLabel="No matching results"
      width={560}
    />
  );
}

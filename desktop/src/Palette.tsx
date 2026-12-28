import { colorScheme, keymap, setColorScheme } from "nsh";
import { ToneCommandDialog, type ToneCommandItem } from "nsh-tone";
import {
  paletteOpen,
  sessions,
  activeId,
  streaming,
  models,
  activeModel,
  newSession,
  openSession,
  refreshSessions,
  stop,
  clearContext,
  changeModel,
} from "./state";

function buildItems(): ToneCommandItem[] {
  const items: ToneCommandItem[] = [
    { id: "action:new", label: "New session", group: "Session", icon: "plus", shortcut: keymap.label("mod+n") },
    { id: "action:stop", label: "Stop turn", group: "Session", icon: "square", disabled: !streaming() },
    { id: "action:clear", label: "Clear context", group: "Session", icon: "trash" },
    { id: "action:refresh", label: "Refresh sessions", group: "Session", icon: "refresh-cw" },
    { id: "action:theme", label: "Toggle light / dark", group: "Appearance", icon: "sun-moon", shortcut: keymap.label("mod+shift+l") },
  ];
  for (const session of sessions()) {
    if (session.archived) continue;
    items.push({
      id: "session:" + session.id,
      label: session.title || session.id,
      group: "Threads",
      icon: "message-square",
      hint: session.cwd,
      checked: session.id === activeId(),
    });
  }
  for (const model of models()) {
    items.push({
      id: "model:" + model.value,
      label: model.label,
      group: "Models",
      icon: "cpu",
      checked: model.value === activeModel(),
    });
  }
  return items;
}

function run(id: string) {
  if (id === "action:new") {
    void newSession();
  } else if (id === "action:stop") {
    void stop();
  } else if (id === "action:clear") {
    void clearContext();
  } else if (id === "action:refresh") {
    void refreshSessions();
  } else if (id === "action:theme") {
    setColorScheme(colorScheme() === "dark" ? "light" : "dark");
  } else if (id.startsWith("session:")) {
    void openSession(id.slice("session:".length));
  } else if (id.startsWith("model:")) {
    void changeModel(id.slice("model:".length));
  }
}

export function Palette() {
  return (
    <ToneCommandDialog
      open={paletteOpen()}
      onOpenChange={(event) => paletteOpen.set(event.open)}
      onSelect={(item) => {
        paletteOpen.set(false);
        run(item.id);
      }}
      items={buildItems()}
      placeholder="Search sessions, models, actions…"
    />
  );
}

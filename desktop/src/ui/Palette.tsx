import { colorScheme, computed, setColorScheme } from "nsh";
import { ToneCommandDialog, type ToneCommandItem } from "nsh-tone";
import { paletteOpen, inspectorOpen } from "../store/ui";
import {
  sessions,
  activeSessionId,
  newSession,
  openSession,
  refreshSessions,
  clearContext,
} from "../store/session";

function commandItems(): ToneCommandItem[] {
  const items: ToneCommandItem[] = [
    {
      id: "new-thread",
      label: "New thread",
      icon: "plus",
      shortcut: "⌘N",
      group: "Threads",
      onSelect: () => void newSession(),
    },
    {
      id: "refresh-threads",
      label: "Refresh threads",
      icon: "refresh-cw",
      group: "Threads",
      onSelect: () => void refreshSessions(),
    },
    {
      id: "clear-context",
      label: "Clear context",
      icon: "scissors",
      group: "Session",
      onSelect: () => void clearContext(),
    },
    {
      id: "toggle-theme",
      label: "Toggle light or dark",
      icon: "sun-moon",
      shortcut: "⌘⇧L",
      group: "View",
      onSelect: () => setColorScheme(colorScheme() === "dark" ? "light" : "dark"),
    },
    {
      id: "toggle-inspector",
      label: "Toggle inspector",
      icon: "sliders-horizontal",
      shortcut: "⌘B",
      group: "View",
      onSelect: () => inspectorOpen.set(!inspectorOpen()),
    },
  ];
  const current = activeSessionId();
  for (const item of sessions()) {
    if (item.archived || item.id === current) continue;
    items.push({
      id: "open-" + item.id,
      label: item.title || item.id,
      icon: "message-square",
      hint: item.cwd,
      group: "Threads",
      onSelect: () => void openSession(item.id),
    });
  }
  return items;
}

export function Palette() {
  const items = computed(() => commandItems());
  return (
    <ToneCommandDialog
      testID="palette"
      open={paletteOpen()}
      items={items()}
      placeholder="Search commands or threads…"
      onOpenChange={(event) => paletteOpen.set(event.open)}
    />
  );
}

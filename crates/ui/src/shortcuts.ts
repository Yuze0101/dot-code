import { platform } from "nsh";

export const SHORTCUTS_KEY = "dotcode.keybindings";
export const SESSION_PREFS_KEY = "dotcode.session_prefs";

export interface ShortcutAction {
  id: string;
  label: string;
  detail: string;
  defaultCombo: string;
}

export const SHORTCUT_ACTIONS: ShortcutAction[] = [
  { id: "new", label: "New conversation", detail: "Start a new conversation in the current folder", defaultCombo: "mod+n" },
  { id: "switcher", label: "Go anywhere", detail: "Search sessions, projects and actions", defaultCombo: "mod+k" },
  { id: "settings", label: "Settings", detail: "Open Settings", defaultCombo: "mod+," },
  { id: "sidebar", label: "Show or hide the sidebar", detail: "Toggle the left sidebar", defaultCombo: "mod+b" },
  { id: "terminal", label: "Terminal", detail: "Show or hide the terminal", defaultCombo: "mod+j" },
  { id: "panel", label: "Side panel", detail: "Show or hide the side panel", defaultCombo: "mod+alt+b" },
  { id: "files", label: "Files", detail: "Open the Files side panel", defaultCombo: "alt+1" },
  { id: "git", label: "Git", detail: "Open the Git side panel", defaultCombo: "alt+2" },
  { id: "tasks", label: "Activity", detail: "Open Activity", defaultCombo: "alt+4" },
  { id: "health", label: "About", detail: "Open Settings on About", defaultCombo: "alt+5" },
];

export const DEFAULT_SHORTCUTS: Record<string, string> = Object.fromEntries(
  SHORTCUT_ACTIONS.map((action) => [action.id, action.defaultCombo]),
);

export function effectiveShortcuts(overrides: Record<string, string>): Record<string, string> {
  return { ...DEFAULT_SHORTCUTS, ...overrides };
}

export function prettyShortcut(combo: string): string {
  if (!combo) {
    return "";
  }
  const parts = combo.split("+");
  const key = parts[parts.length - 1] ?? "";
  const mods = parts.slice(0, -1);
  const mac = platform.os === "macos" || platform.os === "ios";
  const order = mac ? ["ctrl", "alt", "shift", "mod"] : ["mod", "ctrl", "alt", "shift"];
  const symbols: Record<string, string> = mac
    ? { mod: "⌘", alt: "⌥", shift: "⇧", ctrl: "⌃" }
    : { mod: "Ctrl", alt: "Alt", shift: "Shift", ctrl: "Ctrl" };
  const ordered = [
    ...order.filter((mod) => mods.includes(mod)),
    ...mods.filter((mod) => !order.includes(mod)),
  ];
  const label = key === "comma" ? "," : key === "period" ? "." : key === "slash" ? "/" : key.length === 1 ? key.toUpperCase() : key;
  if (mac) {
    return `${ordered.map((mod) => symbols[mod] ?? mod).join("")}${label}`;
  }
  return `${ordered.map((mod) => symbols[mod] ?? mod).concat(label).join("+")}`;
}

export function normalizeKeyCombo(key: string, code: string, modifiers: {
  mod: boolean;
  alt: boolean;
  shift: boolean;
  ctrl: boolean;
}): string | null {
  if (!(modifiers.mod || modifiers.alt || modifiers.ctrl || modifiers.shift)) {
    return null;
  }
  let name = "";
  if (code.startsWith("Key")) {
    name = code.slice(3).toLowerCase();
  } else if (code.startsWith("Digit")) {
    name = code.slice(5);
  } else if (key.length === 1) {
    if (key === ",") name = "comma";
    else if (key === ".") name = "period";
    else if (key === "/") name = "slash";
    else if (key === " ") name = "space";
    else name = key.toLowerCase();
  } else if (key === "Escape" || key === "Tab" || key === "Enter" || key === "Backspace") {
    return null;
  } else {
    name = key.toLowerCase();
  }
  if (!name) {
    return null;
  }
  const mods: string[] = [];
  if (modifiers.mod || modifiers.ctrl) mods.push("mod");
  if (modifiers.alt) mods.push("alt");
  if (modifiers.shift) mods.push("shift");
  if (mods.length === 0) return null;
  return [...mods, name].join("+");
}

const RESERVED: Record<string, true> = {
  "mod+q": true,
  "mod+w": true,
  "mod+r": true,
  "mod+l": true,
  "mod+t": true,
  "mod+c": true,
  "mod+v": true,
  "mod+x": true,
  "mod+z": true,
  "mod+a": true,
};

export function isReservedShortcut(combo: string): boolean {
  return RESERVED[combo] === true;
}

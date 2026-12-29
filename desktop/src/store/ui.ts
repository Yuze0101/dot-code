import { LayoutAnimation, signal } from "nsh";

/** Local UI-only state, never persisted or sent to the daemon. */
export const input = signal("");
export const panelOpen = signal(true);
export const panelWidth = signal(340);
export const activeEditFile = signal<string | null>(null);
export const rightTab = signal<"changes" | "context">("changes");
export const paletteOpen = signal(false);
export const sidebarQuery = signal("");
export const searchOpen = signal(false);
export const showArchived = signal(false);

export function toggleSearch(): void {
  const next = !searchOpen();
  searchOpen.set(next);
  if (!next) sidebarQuery.set("");
}

const PANEL_MOTION = {
  duration: 240,
  update: {
    type: "bezier" as const,
    bezier: [0.23, 1, 0.32, 1] as [number, number, number, number],
    duration: 240,
  },
  create: { type: "easeInEaseOut" as const, duration: 240 },
  delete: { type: "easeInEaseOut" as const, duration: 240 },
};

export function setPanelOpen(open: boolean): void {
  if (panelOpen() === open) return;
  LayoutAnimation.configureNext(PANEL_MOTION);
  panelOpen.set(open);
}

export function togglePanel(): void {
  setPanelOpen(!panelOpen());
}

export function setPaletteOpen(open: boolean): void {
  paletteOpen.set(open);
}

export function togglePalette(): void {
  paletteOpen.set(!paletteOpen());
}

/** Reset per-session UI selection when switching threads. */
export function resetSessionUi(): void {
  activeEditFile.set(null);
}

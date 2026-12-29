import { LayoutAnimation, signal, Storage } from "nsh";

/** Local UI-only state, never persisted or sent to the daemon. */
export const input = signal("");
export const panelOpen = signal(true);
export const panelWidth = signal(340);
export const activeEditFile = signal<string | null>(null);
export const rightTab = signal<"changes" | "context">("changes");
export const paletteOpen = signal(false);
export const showArchived = signal(false);
export const sidebarPinned = signal(true);
export const sidebarHovered = signal(false);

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

let sidebarHoverTimer: ReturnType<typeof setTimeout> | undefined;

function clearSidebarHoverTimer(): void {
  if (sidebarHoverTimer !== undefined) {
    clearTimeout(sidebarHoverTimer);
    sidebarHoverTimer = undefined;
  }
}

/** Hover peek for the collapsed sidebar. Leaving schedules a short grace
 * delay so the pointer can travel from the titlebar toggle into the floating
 * sidebar panel before it closes. */
export function setSidebarHovered(hovered: boolean): void {
  if (sidebarPinned()) {
    clearSidebarHoverTimer();
    return;
  }
  if (hovered) {
    clearSidebarHoverTimer();
    if (!sidebarHovered()) sidebarHovered.set(true);
    return;
  }
  if (sidebarHoverTimer !== undefined) return;
  sidebarHoverTimer = setTimeout(() => {
    sidebarHoverTimer = undefined;
    if (!sidebarPinned()) sidebarHovered.set(false);
  }, 220);
}

export function toggleSidebarPinned(): void {
  LayoutAnimation.configureNext(PANEL_MOTION);
  clearSidebarHoverTimer();
  sidebarHovered.set(false);
  sidebarPinned.set(!sidebarPinned());
}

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

const PINNED_KEY = "dot-code.pinned-sessions";

/** Thread ids pinned to the top of the sidebar (persisted in app storage). */
export const pinnedSessions = signal<string[]>([]);

let pinnedLoaded = false;

export async function loadPinnedSessions(): Promise<void> {
  if (pinnedLoaded) return;
  pinnedLoaded = true;
  try {
    const raw = await Storage.getItem(PINNED_KEY);
    if (!raw) return;
    const parsed: unknown = JSON.parse(raw);
    if (Array.isArray(parsed)) {
      pinnedSessions.set(parsed.filter((id): id is string => typeof id === "string"));
    }
  } catch {
    // Broken or absent storage: start with no pins.
  }
}

function savePinnedSessions(ids: string[]): void {
  void Storage.setItem(PINNED_KEY, JSON.stringify(ids)).catch(() => {});
}

export function isPinned(sessionId: string): boolean {
  return pinnedSessions().includes(sessionId);
}

export function setPinned(sessionId: string, pinned: boolean): void {
  const current = pinnedSessions();
  const has = current.includes(sessionId);
  if (has === pinned) return;
  const next = pinned
    ? [sessionId, ...current]
    : current.filter((id) => id !== sessionId);
  pinnedSessions.set(next);
  savePinnedSessions(next);
}

export function togglePinned(sessionId: string): void {
  setPinned(sessionId, !isPinned(sessionId));
}

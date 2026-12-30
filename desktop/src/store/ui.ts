import type { ComposerAttachment } from "../model/composer";
import { WORKBENCH_MAX_WIDTH, WORKBENCH_MIN_WIDTH } from "../ui/layout";

import { LayoutAnimation, signal, Storage } from "nsh";

/** Local UI-only state, never persisted or sent to the daemon. */
export const input = signal("");
export const composerAttachments = signal<ComposerAttachment[]>([]);
export const panelOpen = signal(true);
export const panelWidth = signal(340);
export const activeEditFile = signal<string | null>(null);
/** Open file tabs in the Files inspector, in open order. */
export const openFileTabs = signal<string[]>([]);
/** Active file tab path in the Files inspector. */
export const activeFilePath = signal<string | null>(null);
/** Files inspector inner split ratio (file list vs editor). */
export const filesSplitRatio = signal(0.36);
export const rightTab = signal<"files" | "changes" | "context" | "jobs">("files");
export const activeJobId = signal<number | null>(null);
export const activeContextIndex = signal<number | null>(null);
export const paletteOpen = signal(false);
export const showArchived = signal(false);
export const sidebarPinned = signal(true);
export const sidebarHovered = signal(false);
/** Stays true while the hover-peek panel slides out after the pointer leaves. */
export const sidebarPeekVisible = signal(false);
/** A thread context menu is open; keep the hover-peek sidebar up meanwhile. */
export const sidebarMenuOpen = signal(false);
export const settingsOpen = signal(false);
export const settingsSection = signal("general");
let sidebarPointerInside = false;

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
let sidebarCloseTimer: ReturnType<typeof setTimeout> | undefined;
const SIDEBAR_SLIDE_MS = 220;

function clearSidebarHoverTimer(): void {
  if (sidebarHoverTimer !== undefined) {
    clearTimeout(sidebarHoverTimer);
    sidebarHoverTimer = undefined;
  }
}

function clearSidebarCloseTimer(): void {
  if (sidebarCloseTimer !== undefined) {
    clearTimeout(sidebarCloseTimer);
    sidebarCloseTimer = undefined;
  }
}

/** Hover peek for the collapsed sidebar. Leaving schedules a short grace
 * delay so the pointer can travel from the titlebar toggle into the floating
 * sidebar panel before it closes. */
export function setSidebarHovered(hovered: boolean): void {
  sidebarPointerInside = hovered;
  if (sidebarPinned()) {
    clearSidebarHoverTimer();
    clearSidebarCloseTimer();
    sidebarPeekVisible.set(false);
    return;
  }
  if (hovered) {
    clearSidebarHoverTimer();
    clearSidebarCloseTimer();
    if (!sidebarPeekVisible()) sidebarPeekVisible.set(true);
    if (!sidebarHovered()) sidebarHovered.set(true);
    return;
  }
  if (sidebarMenuOpen()) return;
  if (sidebarHoverTimer !== undefined) return;
  sidebarHoverTimer = setTimeout(() => {
    sidebarHoverTimer = undefined;
    if (sidebarPinned() || sidebarMenuOpen()) return;
    sidebarHovered.set(false);
    clearSidebarCloseTimer();
    sidebarCloseTimer = setTimeout(() => {
      sidebarCloseTimer = undefined;
      if (!sidebarPinned() && !sidebarHovered() && !sidebarMenuOpen()) {
        sidebarPeekVisible.set(false);
      }
    }, SIDEBAR_SLIDE_MS);
  }, 220);
}

/** Hold the hover-peek sidebar open while a thread menu is open. */
export function setSidebarMenuOpen(open: boolean): void {
  if (sidebarPinned()) {
    sidebarMenuOpen.set(false);
    return;
  }
  sidebarMenuOpen.set(open);
  if (open) {
    clearSidebarHoverTimer();
    clearSidebarCloseTimer();
    if (!sidebarPeekVisible()) sidebarPeekVisible.set(true);
    if (!sidebarHovered()) sidebarHovered.set(true);
    return;
  }
  if (sidebarPointerInside) return;
  if (sidebarHoverTimer !== undefined) return;
  sidebarHoverTimer = setTimeout(() => {
    sidebarHoverTimer = undefined;
    if (sidebarPinned() || sidebarMenuOpen()) return;
    sidebarHovered.set(false);
    clearSidebarCloseTimer();
    sidebarCloseTimer = setTimeout(() => {
      sidebarCloseTimer = undefined;
      if (!sidebarPinned() && !sidebarHovered() && !sidebarMenuOpen()) {
        sidebarPeekVisible.set(false);
      }
    }, SIDEBAR_SLIDE_MS);
  }, 220);
}

export function setSidebarPinned(pinned: boolean): void {
  if (sidebarPinned() === pinned) return;
  toggleSidebarPinned();
}

export function setSettingsOpen(open: boolean): void {
  settingsOpen.set(open);
}

export function toggleSettings(): void {
  settingsOpen.set(!settingsOpen());
}

export function setSettingsSection(id: string): void {
  settingsSection.set(id);
}

export function toggleSidebarPinned(): void {
  LayoutAnimation.configureNext(PANEL_MOTION);
  clearSidebarHoverTimer();
  clearSidebarCloseTimer();
  sidebarPeekVisible.set(false);
  sidebarHovered.set(false);
  sidebarPinned.set(!sidebarPinned());
}

export function setPanelOpen(open: boolean): void {
  if (panelOpen() === open) return;
  LayoutAnimation.configureNext(PANEL_MOTION);
  panelOpen.set(open);
  saveInspectorUi();
}

/** Persist inspector geometry and tab choice so they survive a restart. */
const INSPECTOR_KEY = "dot-code.desktop.inspector";
const RIGHT_TABS = ["files", "changes", "context", "jobs"] as const;

let inspectorLoaded = false;

export async function loadInspectorUi(): Promise<void> {
  if (inspectorLoaded) return;
  inspectorLoaded = true;
  try {
    const raw = await Storage.getItem(INSPECTOR_KEY);
    if (!raw) return;
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return;
    const data = parsed as Record<string, unknown>;
    if (typeof data.open === "boolean") panelOpen.set(data.open);
    if (typeof data.width === "number" && Number.isFinite(data.width)) {
      panelWidth.set(
        Math.max(WORKBENCH_MIN_WIDTH, Math.min(WORKBENCH_MAX_WIDTH, Math.round(data.width))),
      );
    }
    if (typeof data.tab === "string" && (RIGHT_TABS as readonly string[]).includes(data.tab)) {
      rightTab.set(data.tab as typeof RIGHT_TABS[number]);
    }
  } catch {
    // Broken or absent storage: keep the defaults.
  }
}

function saveInspectorUi(): void {
  void Storage.setItem(
    INSPECTOR_KEY,
    JSON.stringify({ open: panelOpen(), width: panelWidth(), tab: rightTab() }),
  ).catch(() => {});
}

export function setPanelWidth(width: number): void {
  if (panelWidth() === width) return;
  panelWidth.set(width);
  saveInspectorUi();
}

export function setRightTab(tab: typeof RIGHT_TABS[number]): void {
  if (rightTab() === tab) return;
  rightTab.set(tab);
  saveInspectorUi();
}

export function togglePanel(): void {
  setPanelOpen(!panelOpen());
}

export function setPaletteOpen(open: boolean): void {
  paletteOpen.set(open);
}

export function openPalette(): void {
  paletteOpen.set(true);
}

export function togglePalette(): void {
  paletteOpen.set(!paletteOpen());
}

/** Reset per-session UI selection when switching threads. */
export function resetSessionUi(): void {
  activeEditFile.set(null);
  openFileTabs.set([]);
  activeFilePath.set(null);
  activeJobId.set(null);
  activeContextIndex.set(null);
  composerAttachments.set([]);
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

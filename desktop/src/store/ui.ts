import { signal } from "nsh";

/** Local UI-only state (never persisted or sent to the daemon). */
export const input = signal("");
export const sessionsQuery = signal("");
export const inspectorOpen = signal(true);
export const inspectorTab = signal("changes");
export const paletteOpen = signal(false);
export const activeEditFile = signal<string | null>(null);

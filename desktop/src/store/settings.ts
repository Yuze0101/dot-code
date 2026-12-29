import { colorScheme, setColorScheme, signal, Storage } from "nsh";
import type { ToneFontSize } from "nsh-tone";

/** Picks made on a local draft thread (model, effort, tool and context
 * window). They are remembered across drafts so a new thread starts with the
 * choices the user last made instead of the daemon defaults. */
export interface DraftPicks {
  model: string | null;
  effort: string | null;
  tool: string | null;
  contextWindow: string | null;
}

export type ThemePreference = "light" | "dark" | "system";
export type UiDensity = "compact" | "default" | "spacious";

const DRAFT_PICKS_KEY = "dot-code.desktop.draftPicks";
const PREFS_KEY = "dot-code.desktop.preferences";

export const draftPicks = signal<DraftPicks>({
  model: null,
  effort: null,
  tool: null,
  contextWindow: null,
});

export const themePreference = signal<ThemePreference>("system");
export const confirmDelete = signal(true);
export const uiFontSize = signal<ToneFontSize>("15");
export const uiDensity = signal<UiDensity>("default");

let loadPromise: Promise<void> | null = null;

function parsePicks(raw: string | null): DraftPicks | null {
  if (!raw) return null;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return null;
    const record = parsed as Record<string, unknown>;
    return {
      model: typeof record.model === "string" ? record.model : null,
      effort: typeof record.effort === "string" ? record.effort : null,
      tool: typeof record.tool === "string" ? record.tool : null,
      contextWindow: typeof record.contextWindow === "string" ? record.contextWindow : null,
    };
  } catch {
    // Broken storage entry: fall back to the daemon defaults.
    return null;
  }
}

interface StoredPreferences {
  theme?: ThemePreference;
  confirmDelete?: boolean;
  fontSize?: ToneFontSize;
  density?: UiDensity;
}

function parsePreferences(raw: string | null): StoredPreferences | null {
  if (!raw) return null;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return null;
    const record = parsed as Record<string, unknown>;
    const prefs: StoredPreferences = {};
    if (record.theme === "light" || record.theme === "dark" || record.theme === "system") {
      prefs.theme = record.theme;
    }
    if (typeof record.confirmDelete === "boolean") prefs.confirmDelete = record.confirmDelete;
    if (typeof record.fontSize === "string") prefs.fontSize = record.fontSize as ToneFontSize;
    if (record.density === "compact" || record.density === "default" || record.density === "spacious") {
      prefs.density = record.density;
    }
    return prefs;
  } catch {
    // Broken storage entry: keep defaults.
    return null;
  }
}

/** Read remembered draft picks and app preferences once; later calls share the first read. */
export function loadDraftPicks(): Promise<void> {
  if (!loadPromise) {
    loadPromise = Promise.all([
      Storage.getItem(DRAFT_PICKS_KEY),
      Storage.getItem(PREFS_KEY),
    ])
      .then(([picksRaw, prefsRaw]) => {
        const picks = parsePicks(picksRaw);
        if (picks) draftPicks.set(picks);
        const prefs = parsePreferences(prefsRaw);
        if (prefs) {
          if (prefs.theme) themePreference.set(prefs.theme);
          if (prefs.confirmDelete !== undefined) confirmDelete.set(prefs.confirmDelete);
          if (prefs.fontSize) uiFontSize.set(prefs.fontSize);
          if (prefs.density) uiDensity.set(prefs.density);
        }
      })
      .catch(() => {
        // Storage unavailable: keep the in-memory values.
      });
  }
  return loadPromise;
}

function saveDraftPicks(picks: DraftPicks): void {
  draftPicks.set(picks);
  void Storage.setItem(DRAFT_PICKS_KEY, JSON.stringify(picks)).catch(() => {});
}

/** Remember a draft pick. Passing `null` clears it, so the composer "Default"
 * entries reset the remembered choice too. */
export function rememberDraftPick(patch: Partial<DraftPicks>): void {
  saveDraftPicks({ ...draftPicks(), ...patch });
}

function savePreferences(): void {
  const prefs: StoredPreferences = {
    theme: themePreference(),
    confirmDelete: confirmDelete(),
    fontSize: uiFontSize(),
    density: uiDensity(),
  };
  void Storage.setItem(PREFS_KEY, JSON.stringify(prefs)).catch(() => {});
}

export function setThemePreference(preference: ThemePreference): void {
  themePreference.set(preference);
  setColorScheme(preference);
  savePreferences();
}

/** Flip between the resolved light and dark themes. */
export function toggleTheme(): void {
  setThemePreference(colorScheme() === "dark" ? "light" : "dark");
}

export function setConfirmDelete(value: boolean): void {
  confirmDelete.set(value);
  savePreferences();
}

export function setUiFontSize(size: ToneFontSize): void {
  uiFontSize.set(size);
  savePreferences();
}

export function setUiDensity(density: UiDensity): void {
  uiDensity.set(density);
  savePreferences();
}

export const DEFAULT_TOOL_MODES = ["auto", "bash", "javascript", "sql"] as const;

export const CONTEXT_WINDOW_OPTIONS = [
  { value: "", label: "Default" },
  { value: "100000", label: "100k" },
  { value: "200000", label: "200k" },
  { value: "400000", label: "400k" },
  { value: "1000000", label: "1M" },
];

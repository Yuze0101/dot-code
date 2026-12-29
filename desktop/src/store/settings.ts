import { colorScheme, setColorScheme, signal, Storage } from "nsh";
import {
  ToneThemeController,
  TONE_ACCENT_IDS,
  TONE_CANVAS_IDS,
  TONE_DENSITIES,
  TONE_FONT_SIZES,
  TONE_FONT_WEIGHTS,
  TONE_MOTION_MODES,
  TONE_RADII,
  type ToneCanvasId,
  type ToneDensity,
  type ToneFontSize,
  type ToneFontWeight,
  type ToneMotionMode,
  type ToneRadius,
} from "nsh-tone";
import {
  CONTEXT_WINDOW_OPTIONS,
  DEFAULT_TOOL_MODES,
  type StoredDraftPicks,
} from "../model/models";

export { CONTEXT_WINDOW_OPTIONS, DEFAULT_TOOL_MODES };

/** Picks made on a local draft thread (model, effort, tool and context
 * window). They are remembered across drafts so a new thread starts with the
 * choices the user last made instead of the daemon defaults. */
export type DraftPicks = StoredDraftPicks;

export type ThemePreference = "light" | "dark" | "system";
export type UiDensity = ToneDensity;

export const DRAFT_PICKS_KEY = "dot-code.desktop.draftPicks";
export const PREFS_KEY = "dot-code.desktop.preferences";

export const draftPicks = signal<DraftPicks>({
  model: null,
  effort: null,
  tool: null,
  contextWindow: null,
});

export const themePreference = signal<ThemePreference>("system");
export const confirmDelete = signal(true);
export const uiCanvas = signal<ToneCanvasId>("neutral");
export const uiAccent = signal("obsidian");
export const uiFontSize = signal<ToneFontSize>("15");
export const uiFontWeight = signal<ToneFontWeight>("normal");
export const uiDensity = signal<UiDensity>("default");
export const uiRadius = signal<ToneRadius>("md");
export const uiMotion = signal<ToneMotionMode>("full");
/** Markdown reply density: compact by default for a Codex-like, tight transcript. */
export const markdownDensity = signal<UiDensity>("compact");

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
  canvas?: ToneCanvasId;
  accent?: string;
  fontSize?: ToneFontSize;
  fontWeight?: ToneFontWeight;
  density?: UiDensity;
  radius?: ToneRadius;
  motion?: ToneMotionMode;
  markdownDensity?: UiDensity;
}

function isOneOf<T extends string>(values: readonly T[], value: unknown): value is T {
  return typeof value === "string" && (values as readonly string[]).includes(value);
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
    if (isOneOf(TONE_CANVAS_IDS, record.canvas)) prefs.canvas = record.canvas;
    if (isOneOf(TONE_ACCENT_IDS, record.accent)) prefs.accent = record.accent;
    if (isOneOf(TONE_FONT_SIZES, record.fontSize)) prefs.fontSize = record.fontSize;
    if (isOneOf(TONE_FONT_WEIGHTS, record.fontWeight)) prefs.fontWeight = record.fontWeight;
    if (isOneOf(TONE_DENSITIES, record.density)) prefs.density = record.density;
    if (isOneOf(TONE_RADII, record.radius)) prefs.radius = record.radius;
    if (isOneOf(TONE_MOTION_MODES, record.motion)) prefs.motion = record.motion;
    if (isOneOf(TONE_DENSITIES, record.markdownDensity)) {
      prefs.markdownDensity = record.markdownDensity;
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
          if (prefs.canvas) uiCanvas.set(prefs.canvas);
          if (prefs.accent) uiAccent.set(prefs.accent);
          if (prefs.fontSize) uiFontSize.set(prefs.fontSize);
          if (prefs.fontWeight) uiFontWeight.set(prefs.fontWeight);
          if (prefs.density) uiDensity.set(prefs.density);
          if (prefs.radius) uiRadius.set(prefs.radius);
          if (prefs.motion) uiMotion.set(prefs.motion);
          if (prefs.markdownDensity) markdownDensity.set(prefs.markdownDensity);
          // Publish every stored UI axis to the global theme once the choices
          // are known; App also mirrors the scoped axes through ToneThemeScope.
          if (
            prefs.canvas ||
            prefs.accent ||
            prefs.fontSize ||
            prefs.fontWeight ||
            prefs.density ||
            prefs.radius ||
            prefs.motion
          ) {
            applyToneThemeConfig();
          }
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
    canvas: uiCanvas(),
    accent: uiAccent(),
    fontSize: uiFontSize(),
    fontWeight: uiFontWeight(),
    density: uiDensity(),
    radius: uiRadius(),
    motion: uiMotion(),
    markdownDensity: markdownDensity(),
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

/** Applies every UI axis to NSH's active theme so token-driven styles follow too. */
function applyToneThemeConfig(): void {
  ToneThemeController.set({
    canvas: uiCanvas(),
    accent: uiAccent(),
    density: uiDensity(),
    fontSize: uiFontSize(),
    radius: uiRadius(),
    fontWeight: uiFontWeight(),
    motion: uiMotion(),
  });
}

export function setUiCanvas(canvas: ToneCanvasId): void {
  uiCanvas.set(canvas);
  applyToneThemeConfig();
  savePreferences();
}

export function setUiAccent(accent: string): void {
  uiAccent.set(accent);
  applyToneThemeConfig();
  savePreferences();
}

export function setUiFontSize(size: ToneFontSize): void {
  uiFontSize.set(size);
  applyToneThemeConfig();
  savePreferences();
}

export function setUiFontWeight(fontWeight: ToneFontWeight): void {
  uiFontWeight.set(fontWeight);
  applyToneThemeConfig();
  savePreferences();
}

export function setUiDensity(density: UiDensity): void {
  uiDensity.set(density);
  applyToneThemeConfig();
  savePreferences();
}

export function setUiRadius(radius: ToneRadius): void {
  uiRadius.set(radius);
  applyToneThemeConfig();
  savePreferences();
}

export function setUiMotion(motion: ToneMotionMode): void {
  uiMotion.set(motion);
  applyToneThemeConfig();
  savePreferences();
}

export function setMarkdownDensity(density: UiDensity): void {
  markdownDensity.set(density);
  savePreferences();
}

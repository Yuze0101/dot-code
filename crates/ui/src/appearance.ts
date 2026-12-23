import type { TranslationKey } from "nsh/i18n";

export interface FontPreset {
  id: string;
  labelKey: TranslationKey;
  family: string;
}

export const DEFAULT_FONT_FAMILY = "";

export const FONT_PRESETS: FontPreset[] = [
  {
    id: "default",
    labelKey: "settings.appearance.text.font_default",
    family: DEFAULT_FONT_FAMILY,
  },
  {
    id: "jetbrains-mono",
    labelKey: "settings.appearance.text.font_jetbrains_mono",
    family: '"JetBrains Mono", "JetBrainsMono Nerd Font", monospace',
  },
  {
    id: "menlo",
    labelKey: "settings.appearance.text.font_menlo",
    family: 'Menlo, Monaco, "Courier New", monospace',
  },
  {
    id: "consolas",
    labelKey: "settings.appearance.text.font_consolas",
    family: 'Consolas, "Courier New", monospace',
  },
  {
    id: "sf-mono",
    labelKey: "settings.appearance.text.font_sf_mono",
    family: '"SF Mono", ui-monospace, Menlo, monospace',
  },
  {
    id: "noto-sans-mono-cjk-sc",
    labelKey: "settings.appearance.text.font_noto_sans_mono_cjk_sc",
    family: '"Noto Sans Mono CJK SC", "Noto Sans Mono", monospace',
  },
  {
    id: "pingfang-sc",
    labelKey: "settings.appearance.text.font_pingfang_sc",
    family: '"PingFang SC", "Microsoft YaHei", sans-serif',
  },
];

export const CUSTOM_FONT_PRESET_ID = "custom";

export const RENDER_SCALE_MIN = 0.8;
export const RENDER_SCALE_MAX = 1.5;
export const DEFAULT_RENDER_SCALE = 1;
export const RENDER_SCALE_PRESETS = [0.8, 0.9, 1, 1.1, 1.2, 1.3, 1.4, 1.5];

const FONT_FAMILY_MAX_LENGTH = 256;
const FONT_FAMILY_FORBIDDEN_CHARS = /[\u0000-\u001f\u007f;{}<>\\]/;

export type FontFamilyError = "empty" | "too_long" | "invalid";

function splitFontFamilies(value: string): string[] | null {
  const parts: string[] = [];
  let current = "";
  let quote: '"' | "'" | null = null;
  for (const ch of value) {
    if (quote !== null) {
      current += ch;
      if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      current += ch;
      continue;
    }
    if (ch === ",") {
      parts.push(current.trim());
      current = "";
      continue;
    }
    current += ch;
  }
  if (quote !== null) {
    return null;
  }
  parts.push(current.trim());
  return parts;
}

function validFontFamilyPart(part: string): boolean {
  if (part.length === 0) {
    return false;
  }
  const first = part[0];
  const last = part[part.length - 1];
  if (first === '"' || first === "'") {
    if (last !== first) {
      return false;
    }
    const inner = part.slice(1, -1).trim();
    return inner.length > 0 && !inner.includes(first);
  }
  return !part.includes('"') && !part.includes("'");
}

export function validateFontFamily(raw: string): FontFamilyError | null {
  const value = raw.trim();
  if (value.length === 0) {
    return "empty";
  }
  if (value.length > FONT_FAMILY_MAX_LENGTH) {
    return "too_long";
  }
  if (FONT_FAMILY_FORBIDDEN_CHARS.test(value)) {
    return "invalid";
  }
  const parts = splitFontFamilies(value);
  if (parts === null || parts.some((part) => !validFontFamilyPart(part))) {
    return "invalid";
  }
  return null;
}

export function normalizeFontFamilyValue(raw: unknown): string {
  if (typeof raw !== "string") {
    return DEFAULT_FONT_FAMILY;
  }
  const value = raw.trim();
  if (value.length === 0) {
    return DEFAULT_FONT_FAMILY;
  }
  return validateFontFamily(value) === null ? value : DEFAULT_FONT_FAMILY;
}

export function migrateLegacyFont(raw: unknown): string {
  if (raw === "serif") {
    return "serif";
  }
  if (raw === "mono") {
    return "monospace";
  }
  return DEFAULT_FONT_FAMILY;
}

export function fontPresetId(family: string): string {
  if (!family) {
    return FONT_PRESETS[0].id;
  }
  return FONT_PRESETS.find((preset) => preset.family === family)?.id ?? CUSTOM_FONT_PRESET_ID;
}

export function fontPresetFamily(id: string): string | null {
  return FONT_PRESETS.find((preset) => preset.id === id)?.family ?? null;
}

export function clampRenderScale(raw: unknown): number {
  let value: number;
  if (typeof raw === "number") {
    value = raw;
  } else if (typeof raw === "string" && raw.trim().length > 0) {
    value = Number(raw);
  } else {
    return DEFAULT_RENDER_SCALE;
  }
  if (!Number.isFinite(value)) {
    return DEFAULT_RENDER_SCALE;
  }
  const clamped = Math.max(RENDER_SCALE_MIN, Math.min(RENDER_SCALE_MAX, value));
  return Math.round(clamped * 100) / 100;
}

export function renderScalePercent(scale: number): number {
  return Math.round(clampRenderScale(scale) * 100);
}

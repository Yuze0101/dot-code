import type { ThemeOption } from "nsh-glyph";
import { tr } from "./i18n";

export type ThemeId = "ascii" | "amber" | "monochrome";

export const THEME_IDS: ThemeId[] = ["ascii", "amber", "monochrome"];
export const DEFAULT_THEME_ID: ThemeId = "ascii";

export function normalizeThemeId(value: unknown): ThemeId {
  if (value === "amber" || value === "monochrome") {
    return value;
  }
  return DEFAULT_THEME_ID;
}

export function themeName(id: ThemeId): string {
  if (id === "amber") {
    return tr("Amber Phosphor", "琥珀荧光");
  }
  if (id === "monochrome") {
    return tr("Monochrome", "单色");
  }
  return tr("ASCII Terminal", "ASCII 终端");
}

export function themeOptions(dark: boolean): ThemeOption[] {
  const asciiPalette = dark ? "asciiDark" : "asciiLight";
  const amberPalette = dark ? "amberDark" : "amberLight";
  const monochromePalette = dark ? "monochromeDark" : "monochromeLight";
  const asciiLabel = dark ? tr("ASCII dark", "ASCII 深色") : tr("ASCII light", "ASCII 浅色");
  const amberLabel = dark ? tr("Amber dark", "琥珀深色") : tr("Amber light", "琥珀浅色");
  const monoLabel = dark
    ? tr("Monochrome dark", "单色深色")
    : tr("Monochrome light", "单色浅色");
  return [
    {
      id: "ascii",
      name: themeName("ascii"),
      description: tr(
        "Paper and carbon surfaces, one signal orange.",
        "纸张与碳黑底色，单一信号橙。",
      ),
      palette: asciiPalette,
      paletteLabel: asciiLabel,
    },
    {
      id: "amber",
      name: themeName("amber"),
      description: tr(
        "Warm amber signal on a dark terminal.",
        "深色终端上的温暖琥珀信号。",
      ),
      palette: amberPalette,
      paletteLabel: amberLabel,
    },
    {
      id: "monochrome",
      name: themeName("monochrome"),
      description: tr(
        "Black and white, never relying on color.",
        "纯黑白配色，不依赖颜色区分。",
      ),
      palette: monochromePalette,
      paletteLabel: monoLabel,
    },
  ];
}

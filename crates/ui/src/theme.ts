import { Theme, type ThemeOption } from "nsh-glyph";
import { t } from "nsh/i18n";

export type ThemeId = "ascii" | "amber" | "monochrome";

export const THEME_IDS: ThemeId[] = ["ascii", "amber", "monochrome"];
export const DEFAULT_THEME_ID: ThemeId = "ascii";

export function selectThemeWithFont(themeId: ThemeId, fontFamily: string): void {
  const fonts = fontFamily
    ? { fontMono: fontFamily, fontDisplay: fontFamily, fontSans: fontFamily }
    : null;
  Theme.selectTheme(themeId, fonts);
}

export function normalizeThemeId(value: unknown): ThemeId {
  if (value === "amber" || value === "monochrome") {
    return value;
  }
  return DEFAULT_THEME_ID;
}

export function themeName(id: ThemeId): string {
  if (id === "amber") {
    return t("theme.name.amber");
  }
  if (id === "monochrome") {
    return t("theme.name.monochrome");
  }
  return t("theme.name.ascii");
}

export function themeOptions(dark: boolean): ThemeOption[] {
  const asciiPalette = dark ? "asciiDark" : "asciiLight";
  const amberPalette = dark ? "amberDark" : "amberLight";
  const monochromePalette = dark ? "monochromeDark" : "monochromeLight";
  const asciiLabel = dark ? t("theme.palette.ascii_dark") : t("theme.palette.ascii_light");
  const amberLabel = dark ? t("theme.palette.amber_dark") : t("theme.palette.amber_light");
  const monoLabel = dark
    ? t("theme.palette.monochrome_dark")
    : t("theme.palette.monochrome_light");
  return [
    {
      id: "ascii",
      name: themeName("ascii"),
      description: t("theme.description.ascii"),
      palette: asciiPalette,
      paletteLabel: asciiLabel,
    },
    {
      id: "amber",
      name: themeName("amber"),
      description: t("theme.description.amber"),
      palette: amberPalette,
      paletteLabel: amberLabel,
    },
    {
      id: "monochrome",
      name: themeName("monochrome"),
      description: t("theme.description.monochrome"),
      palette: monochromePalette,
      paletteLabel: monoLabel,
    },
  ];
}

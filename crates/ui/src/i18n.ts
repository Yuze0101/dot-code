import { Storage, signal } from "nsh";
import { availableLocales, setLocale, t } from "nsh/i18n";

export type LanguagePreference = "system" | "en" | "zh-CN";

export interface LanguageOption {
  value: LanguagePreference;
  label: string;
}

const LANGUAGE_STORAGE_KEY = "dot-code.language";

const LANGUAGE_CHOICES = [
  { value: "en", locale: "en", label: "English" },
  { value: "zh-CN", locale: "zh", label: "简体中文" },
] as const;

const selectedLanguage = signal<LanguagePreference>("system");
const languageListeners = new Set<(preference: LanguagePreference) => void>();

let revision = 0;

export function onLanguagePreferenceChange(
  listener: (preference: LanguagePreference) => void,
): () => void {
  languageListeners.add(listener);
  return () => {
    languageListeners.delete(listener);
  };
}

export function applyServerLanguagePreference(value: string): void {
  if (!isLanguagePreference(value)) {
    return;
  }
  revision += 1;
  applyLanguage(value);
  Promise.resolve(Storage.setItem(LANGUAGE_STORAGE_KEY, value)).catch(() => {});
}

function isLanguagePreference(value: string | null): value is LanguagePreference {
  return value === "system" || value === "en" || value === "zh-CN";
}

function applyLanguage(preference: LanguagePreference) {
  selectedLanguage.set(preference);
  setLocale(preference === "system" ? null : preference);
}

export function languagePreference(): LanguagePreference {
  return selectedLanguage();
}

export function languageOptions(): LanguageOption[] {
  const available = new Set(availableLocales());
  return [
    { value: "system", label: t("settings.language.system") },
    ...LANGUAGE_CHOICES.filter(
      (choice) => available.has(choice.locale) || available.has(choice.value),
    ).map(({ value, label }) => ({ value, label })),
  ];
}

export async function restoreLanguagePreference() {
  const started = revision;
  let saved: string | null;
  try {
    saved = await Storage.getItem(LANGUAGE_STORAGE_KEY);
  } catch {
    return;
  }
  if (started !== revision) {
    return;
  }
  applyLanguage(isLanguagePreference(saved) ? saved : "system");
}

export async function chooseLanguagePreference(next: LanguagePreference) {
  const current = ++revision;
  const previous = selectedLanguage();
  applyLanguage(next);
  try {
    await Storage.setItem(LANGUAGE_STORAGE_KEY, next);
  } catch (error) {
    if (current === revision) {
      applyLanguage(previous);
    }
    throw error;
  }
  for (const listener of languageListeners) {
    try {
      listener(next);
    } catch {
      void 0;
    }
  }
}

export const uiDensity = signal<"comfortable" | "compact">("comfortable");

export function setUiDensity(density: "comfortable" | "compact"): void {
  uiDensity.set(density);
}

export function compactUi(): boolean {
  return uiDensity() === "compact";
}

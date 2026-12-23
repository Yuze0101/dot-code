import { mount, signal } from "nsh";
import { Window } from "nsh/desktop";
import type { AppModel, AppearancePrefs, SettingsPageId } from "../src/app-model";
import { restoreLanguagePreference } from "../src/i18n";
import { SettingsDialog } from "../src/settings";
import { EMPTY_SNAPSHOT } from "../src/workspace-state";

const open = signal(true);
const page = signal<SettingsPageId>("appearance");
const appearance = signal<AppearancePrefs>({
  themeId: "ascii",
  scheme: "system",
  size: 14,
  density: "comfortable",
  fontFamily: "",
  renderScale: 1,
});
const shortcutRecording = signal(false);

const model = {
  state: () => EMPTY_SNAPSHOT,
  activeId: () => null,
  settingsOpen: open,
  settingsPage: page,
  appearance,
  setAppearance: (prefs: AppearancePrefs) => appearance.set(prefs),
  settingsInfo: signal(null),
  toast: () => {},
  shortcutRecording,
  shortcut: () => "",
  setShortcut: () => {},
  resetShortcuts: () => {},
  nextQuestion: () => false,
  setNextQuestion: () => {},
  progressUpdates: () => false,
  setProgressUpdatesScoped: () => {},
  notifyEnabled: signal(false),
  setNotify: async () => true,
  refresh: () => {},
  openDrawer: () => {},
  selectProject: () => {},
  confirm: () => {},
  client: {
    getSettings: () => JSON.stringify({ ok: true, configPath: "" }),
  },
} as unknown as AppModel;

void restoreLanguagePreference();

function App() {
  return (
    <Window id="main">
      <SettingsDialog model={model} />
    </Window>
  );
}

mount(App);

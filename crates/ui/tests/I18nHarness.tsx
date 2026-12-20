import { mount, signal } from "nsh";
import { Window } from "nsh/desktop";
import {
  SettingsWindow,
  type SettingsSnapshot,
} from "../src/components/SettingsWindow";
import { restoreLanguagePreference } from "../src/i18n";

const open = signal(true);
const snapshot = signal<SettingsSnapshot>({
  connection: "",
  model: "",
  profiles: [],
  models: {
    connection: "",
    loading: false,
    models: [],
    error: null,
  },
  approvalPolicy: "allow_all",
  allSessions: false,
  archivedView: false,
  themeId: "ascii-light",
  colorScheme: "light",
});

void restoreLanguagePreference();

function App() {
  return (
    <Window id="main">
      <SettingsWindow
        open={open}
        snapshot={snapshot}
        initialPage="general"
      />
    </Window>
  );
}

mount(App);

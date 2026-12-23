import { cleanup, effect, mount, Storage } from "nsh";
import {
  Application,
  currentWindow,
  isAvailable,
  Menu,
  Window,
  windowState,
} from "nsh/desktop";
import { t } from "nsh/i18n";
import { Workbench } from "dot-code-native";
import { restoreLanguagePreference, languagePreference } from "./src/i18n";
import { WorkspaceView } from "./src/workspace";

const workbench = new Workbench();
const WINDOW_PLACEMENT_KEY = "dot-code.window.placement";
let placementRestored = false;

void restoreLanguagePreference();

function savePlacement() {
  if (!isAvailable) {
    return;
  }
  try {
    const placement = windowState()?.placement;
    if (placement) {
      void Storage.setItem(WINDOW_PLACEMENT_KEY, JSON.stringify(placement)).catch(() => {});
    }
  } catch {
    // The window is not on a desktop.
  }
}

function restorePlacement() {
  if (!isAvailable || placementRestored) {
    return;
  }
  placementRestored = true;
  void Storage.getItem(WINDOW_PLACEMENT_KEY)
    .then((raw) => {
      if (!raw) {
        return;
      }
      try {
        currentWindow().setPlacement(JSON.parse(raw));
      } catch {
        // Ignore malformed or stale placement data.
      }
    })
    .catch(() => {});
}

Application.on("quit", () => {
  savePlacement();
  workbench.shutdown();
});

function App() {
  effect(() => {
    restorePlacement();
  });
  cleanup(() => savePlacement());
  effect(() => {
    if (!isAvailable) {
      return;
    }
    languagePreference();
    Menu.setApplicationMenu([
      {
        label: t("app.menu.file"),
        submenu: [
          {
            label: t("app.menu.new_conversation"),
            shortcut: "mod+n",
            onSelect: () => {
              workbench.newChat("");
            },
          },
          { type: "separator" },
          { role: "close" },
          { role: "quit" },
        ],
      },
      {
        label: t("app.menu.edit"),
        submenu: [
          { role: "undo" },
          { role: "redo" },
          { type: "separator" },
          { role: "cut" },
          { role: "copy" },
          { role: "paste" },
          { role: "selectAll" },
        ],
      },
      {
        label: t("app.menu.window"),
        submenu: [
          { role: "minimize" },
          { role: "zoom" },
          { type: "separator" },
          { role: "toggleFullScreen" },
        ],
      },
    ]);
  });
  return <WorkspaceView client={workbench} />;
}

mount(() => (
  <Window id="main" onBoundsChange={() => savePlacement()}>
    <App />
  </Window>
));

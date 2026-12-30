import { colorScheme, effect, keymap, mount, setColorScheme, View } from "nsh";
import { Window } from "nsh/desktop";
import "nsh-tone/fonts/system";
import { ToneApp, ToneThemeScope } from "nsh-tone";
import { Chrome } from "./src/ui/Chrome";
import { Sidebar } from "./src/ui/Sidebar";
import { Workspace } from "./src/ui/Workspace";
import { Palette } from "./src/ui/Palette";
import { Settings } from "./src/ui/Settings";
import { DeleteConfirmDialog } from "./src/ui/DeleteConfirm";
import { ProjectDialogs } from "./src/ui/ProjectDialogs";
import { bootstrap, newSession } from "./src/store/session";
import {
  loadInspectorUi,
  loadPinnedSessions,
  settingsOpen,
  sidebarPinned,
  togglePalette,
  togglePanel,
} from "./src/store/ui";
import {
  loadDraftPicks,
  themePreference,
  toggleTheme,
  uiDensity,
  uiFontSize,
  uiFontWeight,
  uiMotion,
  uiRadius,
} from "./src/store/settings";
import {
  PANEL_GAP,
  TITLEBAR_HEIGHT,
  WINDOW_GUTTER,
} from "./src/ui/layout";

function App() {
  effect(() => {
    void Promise.resolve().then(() => bootstrap());
  });

  effect(() => {
    void loadPinnedSessions();
    void loadInspectorUi();
    void loadDraftPicks().then(() => setColorScheme(themePreference()));
  });

  effect(() => {
    themePreference();
    colorScheme();
  });

  keymap.bind({
    "mod+n": () => void newSession(),
    "mod+b": togglePanel,
    "mod+k": togglePalette,
    "mod+shift+l": toggleTheme,
  });

  return (
    <ToneApp testID="app">
      <ToneThemeScope
        density={uiDensity()}
        fontSize={uiFontSize()}
        radius={uiRadius()}
        fontWeight={uiFontWeight()}
        motion={uiMotion()}
      >
      <View style={{ flex: 1, flexDirection: "column" }}>
        <Chrome />
        <View
          style={{
            flex: 1,
            minHeight: 0,
            position: "relative",
            flexDirection: "row",
            gap: sidebarPinned() && !settingsOpen() ? PANEL_GAP : 0,
            paddingHorizontal: WINDOW_GUTTER,
            paddingTop: 4,
            paddingBottom: WINDOW_GUTTER,
          }}
        >
          {settingsOpen() ? (
            <Settings />
          ) : (
            <>
              <Sidebar />
              <Workspace />
            </>
          )}
        </View>
        <Palette />
        <DeleteConfirmDialog />
        <ProjectDialogs />
      </View>
      </ToneThemeScope>
    </ToneApp>
  );
}

mount(() => (
  <Window
    id="main"
    title="dot-code"
    defaultSize={{ width: 1360, height: 860 }}
    minSize={{ width: 860, height: 560 }}
    backdrop="sidebar"
    titleBar={{ style: "hidden", height: TITLEBAR_HEIGHT }}
    restoreBounds
  >
    {App}
  </Window>
));

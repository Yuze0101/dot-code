import { colorScheme, platform, setColorScheme, View } from "nsh";
import { currentWindow } from "nsh/desktop";
import { ToneButton, ToneDesktopTitlebar } from "nsh-tone";
import { keymap } from "nsh";
import { panelOpen, togglePalette, togglePanel } from "../store/ui";

/** Minimal window chrome wired to real window controls. */
export function Chrome() {
  const win = currentWindow();
  const isMac = platform.os === "macos";
  const toggleMaximize = (): void => {
    const mode = win.state()?.mode;
    win.setMode(mode === "maximized" || mode === "fullScreen" ? "normal" : "maximized");
  };

  return (
    <ToneDesktopTitlebar
      testID="titlebar"
      title="dot-code"
      platform={isMac ? "macos" : "windows"}
      nativeTrafficLights={isMac}
      onMinimize={() => win.minimize()}
      onMaximize={toggleMaximize}
      onClose={() => win.close()}
      style={{ borderBottomWidth: 0, boxShadow: [] }}
      right={
        <View style={{ flexDirection: "row", alignItems: "center", gap: 2 }}>
          <ToneButton
            testID="open-palette"
            icon="search"
            variant="ghost"
            size="icon-sm"
            accessibilityLabel={"Command palette (" + keymap.label("mod+k") + ")"}
            onPress={togglePalette}
          />
          <ToneButton
            testID="toggle-theme"
            icon="sun-moon"
            variant="ghost"
            size="icon-sm"
            accessibilityLabel="Toggle light or dark"
            onPress={() => setColorScheme(colorScheme() === "dark" ? "light" : "dark")}
          />
          <ToneButton
            testID="toggle-workbench"
            icon="layers"
            variant={panelOpen() ? "secondary" : "ghost"}
            size="icon-sm"
            accessibilityLabel="Toggle changes panel"
            onPress={togglePanel}
          />
        </View>
      }
    />
  );
}

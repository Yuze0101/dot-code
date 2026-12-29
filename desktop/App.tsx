import { effect, mount, keymap, colorScheme, setColorScheme, View } from "nsh";
import { Window } from "nsh/desktop";
import "nsh-tone/fonts/system";
import { ToneApp, ToneAppShell } from "nsh-tone";
import { Sidebar, SidebarFooter, Brand } from "./src/ui/Sidebar";
import { TopBar } from "./src/ui/TopBar";
import { Thread } from "./src/ui/Thread";
import { Composer } from "./src/ui/Composer";
import { Inspector } from "./src/ui/Inspector";
import { Palette } from "./src/ui/Palette";
import { bootstrap, newSession } from "./src/store/session";
import { inspectorOpen, paletteOpen } from "./src/store/ui";
import { INSPECTOR_WIDTH, SIDEBAR_WIDTH } from "./src/ui/layout";

function App() {
  effect(() => {
    void Promise.resolve().then(() => bootstrap());
  });

  effect(() => {
    colorScheme();
  });

  keymap.bind({
    "mod+k": () => paletteOpen.set(true),
    "mod+n": () => void newSession(),
    "mod+b": () => inspectorOpen.set(!inspectorOpen()),
    "mod+shift+l": () => setColorScheme(colorScheme() === "dark" ? "light" : "dark"),
  });

  return (
    <ToneApp testID="app">
      <ToneAppShell
        testID="shell"
        sidebarWidth={SIDEBAR_WIDTH}
        inspectorWidth={INSPECTOR_WIDTH}
        padded={false}
        maxWidth="full"
        sidebarHeader={<Brand />}
        sidebar={<Sidebar />}
        sidebarFooter={<SidebarFooter />}
        header={<TopBar />}
        inspector={<Inspector />}
        inspectorTitle="Inspector"
        inspectorOpen={inspectorOpen()}
        onInspectorClose={() => inspectorOpen.set(false)}
      >
        <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }}>
          <Thread />
          <Composer />
        </View>
      </ToneAppShell>
      <Palette />
    </ToneApp>
  );
}

mount(() => (
  <Window id="main" title="dot-code">
    {App}
  </Window>
));

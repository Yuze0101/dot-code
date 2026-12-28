import { effect, mount, Text, View, colorScheme, keymap, setColorScheme } from "nsh";
import { Window } from "nsh/desktop";
import "nsh-tone/fonts/system";
import { ToneApp, ToneAppShell, ToneBadge, ToneStatusView } from "nsh-tone";
import { Sidebar } from "./src/Sidebar";
import { TopBar } from "./src/TopBar";
import { Thread } from "./src/Thread";
import { Composer } from "./src/Composer";
import { Inspector } from "./src/Inspector";
import { Palette } from "./src/Palette";
import {
  bootstrap,
  status,
  statusError,
  inspectorOpen,
  paletteOpen,
  retryBootstrap,
  newSession,
} from "./src/state";

function App() {
  effect(() => {
    void Promise.resolve().then(() => bootstrap());
  });

  keymap.bind({
    "mod+k": () => paletteOpen.set(true),
    "mod+n": () => void newSession(),
    "mod+b": () => inspectorOpen.set(!inspectorOpen()),
    "mod+shift+l": () => setColorScheme(colorScheme() === "dark" ? "light" : "dark"),
  });

  return (
    <ToneApp>
      <ToneAppShell
        sidebarWidth={264}
        sidebarHeader={
          <View style={{ paddingHorizontal: 12, paddingVertical: 10, flexDirection: "row", alignItems: "center", gap: 8 }}>
            <Text class="font-semibold text-tone-ink" style={{ fontSize: 15 }}>dot-code</Text>
            <ToneBadge label="desktop" tone="neutral" variant="outline" size="sm" />
          </View>
        }
        sidebar={<Sidebar />}
        header={<TopBar />}
        inspector={inspectorOpen() ? <Inspector /> : undefined}
        inspectorTitle="Inspector"
        inspectorWidth={340}
        inspectorOpen={inspectorOpen()}
        onInspectorClose={() => inspectorOpen.set(false)}
      >
        {status() === "error" ? (
          <ToneStatusView
            status="offline"
            title="Daemon unavailable"
            description={statusError() || "Cannot reach the local dot-code daemon."}
            primaryAction={{ label: "Retry", onClick: () => retryBootstrap() }}
          />
        ) : (
          <View style={{ flex: 1, minHeight: 0, gap: 12, paddingHorizontal: 16, paddingVertical: 12 }}>
            <Thread />
            <Composer />
          </View>
        )}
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

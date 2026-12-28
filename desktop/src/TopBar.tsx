import { Text, View, colorScheme, setColorScheme } from "nsh";
import { ToneBadge, ToneButton } from "nsh-tone";
import {
  activeTitle,
  activeCwd,
  activeModel,
  activeEffort,
  running,
  streaming,
  inspectorOpen,
  paletteOpen,
  contextPercent,
  statusError,
} from "./state";

function baseName(path: string): string {
  const parts = (path || "").split("/").filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path || "workspace";
}

export function TopBar() {
  return (
    <View
      class="border-b border-tone-border"
      style={{ flexDirection: "row", alignItems: "center", gap: 8, paddingHorizontal: 16, paddingVertical: 10 }}
    >
      <View style={{ flex: 1, minWidth: 0, gap: 2 }}>
        <Text class="font-semibold text-tone-ink" style={{ fontSize: 15 }}>{activeTitle()}</Text>
        <Text class="text-tone-ink-muted" style={{ fontSize: 12 }}>{baseName(activeCwd()) + " · " + activeCwd()}</Text>
      </View>
      {running() ? <ToneBadge label={streaming() ? "working" : "running"} tone="accent" dot size="sm" /> : null}
      {activeModel() ? <ToneBadge label={activeModel()} tone="neutral" variant="outline" size="sm" /> : null}
      {activeEffort() ? <ToneBadge label={"effort " + activeEffort()} tone="neutral" variant="outline" size="sm" /> : null}
      {contextPercent() !== undefined ? (
        <ToneBadge label={(contextPercent() ?? 0) + "% ctx"} tone={(contextPercent() ?? 0) >= 80 ? "danger" : "neutral"} size="sm" />
      ) : null}
      {statusError() ? <ToneBadge label="error" tone="danger" dot size="sm" /> : null}
      <ToneButton icon="search" variant="ghost" size="icon-sm" accessibilityLabel="Open command palette" onPress={() => paletteOpen.set(true)} />
      <ToneButton
        icon="sun-moon"
        variant="ghost"
        size="icon-sm"
        accessibilityLabel="Toggle light or dark"
        onPress={() => setColorScheme(colorScheme() === "dark" ? "light" : "dark")}
      />
      <ToneButton
        icon="layers"
        variant={inspectorOpen() ? "secondary" : "ghost"}
        size="icon-sm"
        accessibilityLabel="Toggle inspector"
        onPress={() => inspectorOpen.set(!inspectorOpen())}
      />
    </View>
  );
}

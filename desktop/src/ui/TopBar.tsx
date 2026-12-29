import { Text, View, colorScheme, setColorScheme } from "nsh";
import {
  ToneBadge,
  ToneButton,
  ToneInlineEdit,
  ToneToolbar,
  ToneToolbarGroup,
} from "nsh-tone";
import {
  renameSession,
  sessionError,
  sessionCwd,
  sessionRunning,
  sessionStreaming,
  sessionTitle,
} from "../store/session";
import { inspectorOpen, paletteOpen } from "../store/ui";

function baseName(path: string): string {
  const parts = (path || "").split("/").filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path || "";
}

export function TopBar() {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 8, minWidth: 0 }}>
      <View style={{ flex: 1, minWidth: 0, gap: 1 }}>
        <ToneInlineEdit
          testID="thread-title"
          size="lg"
          value={sessionTitle() || ""}
          placeholder="Untitled thread"
          accessibilityLabel="Thread title"
          allowEmpty={false}
          selectAllOnFocus
          onSave={(value) => renameSession(value)}
        />
        <Text class="text-xs text-tone-ink-muted" style={{ numberOfLines: 1 }}>
          {sessionCwd()
            ? baseName(sessionCwd()) + " · " + sessionCwd()
            : "No workspace selected"}
        </Text>
      </View>
      {sessionRunning() ? (
        <ToneBadge
          label={sessionStreaming() ? "working" : "running"}
          tone="accent"
          dot
          size="sm"
        />
      ) : null}
      {sessionError() ? (
        <ToneBadge label="error" tone="danger" dot size="sm" />
      ) : null}
      <ToneToolbar
        accessibilityLabel="View controls"
        variant="ghost"
        size="sm"
      >
        <ToneToolbarGroup accessibilityLabel="View">
          <ToneButton
            icon="search"
            variant="ghost"
            size="icon-sm"
            accessibilityLabel="Open command palette"
            onPress={() => paletteOpen.set(true)}
          />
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
        </ToneToolbarGroup>
      </ToneToolbar>
    </View>
  );
}

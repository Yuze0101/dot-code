import { Text, View } from "nsh";
import { ToneAlert, ToneBadge } from "nsh-tone";
import { baseName } from "../model/sessions";
import {
  sessionBusy,
  sessionCwd,
  sessionError,
  sessionStreaming,
  sessionTitle,
} from "../store/session";
import { Thread } from "./Thread";
import { Composer } from "./Composer";
import { borderSubtle, ink, inkMuted } from "./theme";

function Header() {
  const workspace = () => {
    const cwd = sessionCwd();
    return cwd ? baseName(cwd) + " · " + cwd : "No workspace";
  };
  return (
    <View
      testID="conversation-header"
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 10,
        paddingHorizontal: 24,
        paddingVertical: 12,
        borderBottomWidth: 1,
        borderBottomColor: borderSubtle(),
      }}
    >
      <View style={{ flex: 1, minWidth: 0, gap: 1 }}>
        <Text
          testID="session-title"
          style={{ fontSize: 14, fontWeight: 600, color: ink(), numberOfLines: 1 }}
        >
          {sessionTitle()}
        </Text>
        <Text style={{ fontSize: 12, color: inkMuted(), numberOfLines: 1 }}>
          {workspace()}
        </Text>
      </View>
      {sessionBusy() ? (
        <ToneBadge
          testID="turn-status"
          label={sessionStreaming() ? "Working" : "Running"}
          tone="accent"
          dot
          size="sm"
        />
      ) : null}
    </View>
  );
}

/** Conversation column: compact header, thread and composer. */
export function Conversation() {
  return (
    <View style={{ flex: 1, minWidth: 0, minHeight: 0, flexDirection: "column" }}>
      <Header />
      {sessionError() ? (
        <View style={{ paddingHorizontal: 24, paddingTop: 8 }}>
          <ToneAlert tone="destructive">{sessionError()}</ToneAlert>
        </View>
      ) : null}
      <Thread />
      <Composer />
    </View>
  );
}

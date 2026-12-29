import { View } from "nsh";
import { TonePromptComposer } from "nsh-tone";
import { sessionBusy, stop, submit } from "../store/session";
import { input } from "../store/ui";
import { THREAD_COLUMN_WIDTH } from "./layout";

/** Composer docked under the conversation column. */
export function Composer() {
  return (
    <View
      style={{
        paddingHorizontal: 24,
        paddingBottom: 20,
        paddingTop: 8,
        alignItems: "center",
      }}
    >
      <View style={{ width: "100%", maxWidth: THREAD_COLUMN_WIDTH }}>
        <TonePromptComposer
          testID="composer"
          value={input()}
          onChange={(value) => input.set(value)}
          onSubmit={() => void submit()}
          onStop={() => void stop()}
          streaming={sessionBusy()}
          placeholder="Ask dot-code to build, fix, or explain…"
          style={{ width: "100%" }}
        />
      </View>
    </View>
  );
}

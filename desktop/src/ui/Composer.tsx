import { computed, View } from "nsh";
import {
  TonePromptComposer,
  type ToneModelOption,
  type ToneSlashCommand,
} from "nsh-tone";
import {
  submit,
  stop,
  newSession,
  clearContext,
  changeModel,
  changeEffort,
  models,
  sessionBusy,
  sessionContextPercent,
  sessionEffort,
  sessionModel,
} from "../store/session";
import { input } from "../store/ui";
import { compactNumber } from "../model/protocol";

const slashCommands: ToneSlashCommand[] = [
  { id: "new", command: "/new", label: "New thread", description: "Start a fresh thread" },
  { id: "clear", command: "/clear", label: "Clear context", description: "Drop the session context" },
  { id: "stop", command: "/stop", label: "Stop turn", description: "Cancel the running turn" },
];

export function Composer() {
  const streaming = () => sessionBusy();
  const options = computed<ToneModelOption[]>(() =>
    models().map((option) => ({
      value: option.value,
      label: option.label,
      description: option.description,
      contextWindow: option.contextWindow ? compactNumber(option.contextWindow) : undefined,
    })),
  );
  return (
    <View style={{ paddingHorizontal: 24, paddingBottom: 20, paddingTop: 8 }}>
      <View style={{ width: "100%", maxWidth: 760, alignSelf: "center" }}>
        <TonePromptComposer
          testID="composer"
          value={input()}
          onChange={(value) => input.set(value)}
          onSubmit={() => void submit()}
          onStop={() => void stop()}
          streaming={streaming()}
          placeholder="Ask dot-code to build, fix, or explain…"
          slashCommands={slashCommands}
          onSelectSlashCommand={(command) => {
            if (command.id === "new") void newSession();
            else if (command.id === "clear") void clearContext();
            else if (command.id === "stop") void stop();
          }}
          models={options()}
          model={sessionModel()}
          onModelChange={(next) => void changeModel(next)}
          modelParams={{ reasoning: sessionEffort() !== null && sessionEffort() !== "none" }}
          onModelParamsChange={(next) =>
            void changeEffort(next.reasoning ? sessionEffort() ?? "high" : null)
          }
          contextPercent={sessionContextPercent()}
        />
      </View>
    </View>
  );
}

import { TonePromptComposer, type ToneSlashCommand } from "nsh-tone";
import {
  input,
  streaming,
  models,
  activeModel,
  activeEffort,
  contextPercent,
  submit,
  stop,
  changeModel,
  changeEffort,
  newSession,
  clearContext,
} from "./state";

const slashCommands: ToneSlashCommand[] = [
  { id: "new", command: "/new", label: "New session", description: "Start a fresh thread" },
  { id: "clear", command: "/clear", label: "Clear context", description: "Drop the session context" },
  { id: "stop", command: "/stop", label: "Stop turn", description: "Cancel the running turn" },
];

export function Composer() {
  return (
    <TonePromptComposer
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
      models={models()}
      model={activeModel()}
      onModelChange={(next) => void changeModel(next)}
      modelParams={{ reasoning: activeEffort() !== "none" }}
      onModelParamsChange={(next) => void changeEffort(next.reasoning ? "high" : "none")}
      contextPercent={contextPercent()}
      testID="composer"
    />
  );
}

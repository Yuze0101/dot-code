import { mount } from "nsh";
import { Application, Window } from "nsh/desktop";
import { Workbench } from "dot-code-native";
import { restoreLanguagePreference } from "./src/i18n";
import { WorkspaceView } from "./src/workspace";

const workbench = new Workbench();

void restoreLanguagePreference();

Application.on("quit", () => {
  workbench.shutdown();
});

function App() {
  return <WorkspaceView client={workbench} />;
}

mount(() => (
  <Window id="main">
    <App />
  </Window>
));

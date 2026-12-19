import { mount } from "nsh";
import { Window } from "nsh/desktop";
import { Workbench } from "dot-code-native";
import { WorkspaceView } from "./src/workspace";

const workbench = new Workbench();

function App() {
  return <WorkspaceView client={workbench} />;
}

mount(() => (
  <Window id="main">
    <App />
  </Window>
));

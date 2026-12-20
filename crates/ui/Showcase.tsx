import { mount } from "nsh";
import { Window } from "nsh/desktop";
import { Showcase } from "./src/showcase";

mount(() => (
  <Window id="main">
    <Showcase />
  </Window>
));

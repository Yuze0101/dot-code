import { Toaster } from "nsh-glyph";
import type { AppModel } from "./app-model";

export function Toasts(_props: { model: AppModel }) {
  return <Toaster position="bottomRight" visibleToasts={4} />;
}

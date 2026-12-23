import * as nsh from "nsh";
import { platform } from "nsh";
import { clampRenderScale } from "./appearance";

type UiScaleSetter = (scale: number) => void;

function isUiScaleSetter(value: unknown): value is UiScaleSetter {
  return typeof value === "function";
}

function uiScaleSetter(): UiScaleSetter | null {
  const candidate: unknown = Reflect.get(nsh, "setUiScale");
  return isUiScaleSetter(candidate) ? candidate : null;
}

export function renderScaleSupported(): boolean {
  return platform.idiom !== "terminal" && uiScaleSetter() !== null;
}

export function applyRenderScale(scale: number): boolean {
  if (platform.idiom === "terminal") {
    return false;
  }
  const set = uiScaleSetter();
  if (!set) {
    return false;
  }
  set(clampRenderScale(scale));
  return true;
}

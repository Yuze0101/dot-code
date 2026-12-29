import { expect, test } from "nsh/test";
import {
  contextPercent,
  effortLevels,
  formatCompact,
  formatCost,
  formatDuration,
  modelLabel,
} from "./models";
import type { ModelInfo } from "./types";

test("model helpers format labels, compact counts and costs", () => {
  const info: ModelInfo = { id: "gpt-5", display_name: "GPT-5", context_window: 128000 };
  expect(modelLabel(info)).toBe("GPT-5");
  expect(modelLabel(undefined)).toBe("");
  expect(formatCompact(950)).toBe("950");
  expect(formatCompact(1500)).toBe("1.5K");
  expect(formatCompact(2_000_000)).toBe("2M");
  expect(formatDuration(450)).toBe("450ms");
  expect(formatDuration(1500)).toBe("1.5s");
  expect(formatDuration(65_000)).toBe("1m 5s");
  expect(formatCost(0.0123)).toBe("$0.012");
  expect(formatCost(null)).toBe("—");
});

test("effort levels come from the model catalog with a default fallback", () => {
  const models: ModelInfo[] = [
    { id: "a", reasoning_efforts: ["low", "high"] },
    { id: "b", reasoning_efforts: [] },
  ];
  expect(effortLevels(models, "a")).toEqual(["low", "high"]);
  expect(effortLevels(models, "b")).toEqual(["low", "medium", "high", "xhigh", "max"]);
  expect(effortLevels(models, null)).toEqual(["low", "medium", "high", "xhigh", "max"]);
});

test("context percent clamps and guards zero windows", () => {
  expect(contextPercent(500, 1000)).toBe(50);
  expect(contextPercent(2000, 1000)).toBe(100);
  expect(contextPercent(100, 0)).toBe(0);
  expect(contextPercent(100, null)).toBe(0);
});

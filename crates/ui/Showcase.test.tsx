import { expect, open, test } from "nsh/test";

function contains(app: { texts: () => string[] }, value: string): boolean {
  return app.texts().some((text) => text.includes(value));
}

test("showcase renders every project component state matrix", async () => {
  const app = await open("./Showcase.tsx", {
    width: 1280,
    height: 800,
    platform: "macos",
  });
  await app.waitFor("id:showcase");
  for (const section of [
    "project-picker",
    "trust-prompt",
    "model-effort-picker",
    "plan-card",
    "plan-handoff",
    "approval-card",
    "thinking-block",
    "context-meter",
    "checkpoint-actions",
    "undo-preview",
    "activity-inbox",
    "provider-card",
    "oauth-device-flow",
    "question-card",
    "reconnect",
    "home-start",
    "side-question-sheet",
    "approval-queue",
    "permission-rule",
    "auto-approve",
    "compaction-divider",
    "subagent-bar",
    "subagent-chip",
    "job-row",
    "usage-limit-banner",
    "session-recap-card",
    "turn-stats-row",
    "checkpoint-timeline",
    "rewind-button",
    "session-info-panel",
    "branch-selector",
    "file-preview-pane",
    "turn-done-toast",
    "provider-notice",
    "terminal-tabs",
    "integration-list",
    "settings-window",
  ]) {
    expect(app.shows(`id:showcase-${section}`)).toBe(true);
  }
  expect(contains(app, "QuestionCard")).toBe(true);
  expect(contains(app, ":: SCOPE")).toBe(true);
  expect(app.shows("id:turn-done-toast-sess-1")).toBe(false);
});

test("settings window is wide at desktop and wraps navigation when narrow", async () => {
  const app = await open("./Showcase.tsx", {
    width: 1280,
    height: 800,
    platform: "macos",
  });
  await app.waitFor("id:showcase");
  await app.press("label:打开设置窗口");
  await app.waitFor("id:settings-window");
  const window = app.layout("id:settings-window");
  expect(window).not.toBeNull();
  expect(window!.width).toBeGreaterThanOrEqual(760);
  expect(window!.width).toBeLessThanOrEqual(1040);
  expect(app.layout("id:settings-nav")!.width).toBe(168);
  for (const page of [
    "general",
    "appearance",
    "models",
    "context",
    "shortcuts",
    "tools",
    "data",
    "about",
  ]) {
    await app.press(`id:settings-page-${page}`);
    await app.waitFor("id:settings-page-title");
  }
  await app.press("label:关闭设置窗口");
  await app.waitFor("id:settings-window", { state: "gone" });

  const narrow = await open("./Showcase.tsx", {
    width: 700,
    height: 640,
    platform: "macos",
  });
  await narrow.waitFor("id:showcase");
  await narrow.press("label:打开设置窗口");
  await narrow.waitFor("id:settings-window");
  const narrowWindow = narrow.layout("id:settings-window");
  expect(narrowWindow).not.toBeNull();
  if (narrowWindow!.width < 760) {
    const first = narrow.layout("id:settings-page-general")!;
    const second = narrow.layout("id:settings-page-appearance")!;
    const last = narrow.layout("id:settings-page-about")!;
    expect(second.x).toBeGreaterThan(first.x);
    expect(last.y).toBeGreaterThan(first.y);
  }
}, 90000);

test("showcase approval and undo preview interactions stay truthfully wired", async () => {
  const app = await open("./Showcase.tsx", {
    width: 1280,
    height: 800,
    platform: "macos",
  });
  await app.waitFor("id:showcase-reconnect");
  await app.press("label:Allow once >> nth=0");
  await app.waitUntil(() => contains(app, "DECIDED / allowed_once"));
  await app.press("label:OVERWRITE RISK");
  await app.waitFor("id:undo-preview-body");
  expect(contains(app, "[OVERWRITE!]")).toBe(true);
  await app.press("label:Review overwrite before undo");
  await app.press("label:Confirm overwrite and revert step");
  await app.waitUntil(() =>
    contains(app, "CONFIRMED / step 3 / overwrite=yes"),
  );
});

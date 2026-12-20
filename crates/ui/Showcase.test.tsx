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
});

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

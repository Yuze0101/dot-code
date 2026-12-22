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
    "highlights-dialog",
    "recovery-card",
    "incoming-message-row",
    "review-header",
    "session-fork-dialog",
    "worktree-badge",
    "git-action-menu",
    "commit-box",
    "tool-permissions-table",
  ]) {
    expect(app.shows(`id:showcase-${section}`)).toBe(true);
  }
  expect(contains(app, "QuestionCard")).toBe(true);
  expect(contains(app, ":: SCOPE")).toBe(true);
  expect(app.shows("id:turn-done-toast-sess-1")).toBe(false);
});

test("settings window is wide at desktop and fits navigation when narrow", async () => {
  const app = await open("./Showcase.tsx", {
    width: 1280,
    height: 800,
    platform: "macos",
  });
  await app.waitFor("id:showcase");
  await app.press("label:Open settings window");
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
  await app.press("label:Close settings window");
  await app.waitFor("id:settings-window", { state: "gone" });

  const narrow = await open("./Showcase.tsx", {
    width: 700,
    height: 640,
    platform: "macos",
  });
  await narrow.waitFor("id:showcase");
  await narrow.press("label:Open settings window");
  await narrow.waitFor("id:settings-window");
  const narrowWindow = narrow.layout("id:settings-window");
  expect(narrowWindow).not.toBeNull();
  if (narrowWindow!.width < 760) {
    const first = narrow.layout("id:settings-page-general")!;
    const second = narrow.layout("id:settings-page-appearance")!;
    const last = narrow.layout("id:settings-page-about")!;
    expect(second.x).toBeGreaterThan(first.x);
    expect(last.y > first.y || last.x > first.x).toBe(true);
    expect(last.x + last.width).toBeLessThanOrEqual(narrowWindow!.width);
  }
}, 90000);

test("highlights and session fork dialogs reach their desktop widths and fit narrow windows", async () => {
  const wide = await open("./Showcase.tsx", {
    width: 1280,
    height: 800,
    platform: "macos",
  });
  await wide.waitFor("id:showcase");

  await wide.press("label:Open release highlights page 1");
  await wide.waitFor("id:highlights-dialog");
  const highlights = wide.layout("id:highlights-dialog")!;
  expect(highlights.width).toBeGreaterThanOrEqual(600);
  expect(highlights.width).toBeLessThanOrEqual(640);
  await wide.press("label:Got it, close what's new");
  await wide.waitFor("id:highlights-dialog", { state: "gone" });

  await wide.press("label:Fork dialog: default");
  await wide.waitFor("id:session-fork-dialog");
  const fork = wide.layout("id:session-fork-dialog")!;
  expect(fork.width).toBeGreaterThanOrEqual(600);
  expect(fork.width).toBeLessThanOrEqual(620);
  await wide.press("label:Cancel fork");
  await wide.waitFor("id:session-fork-dialog", { state: "gone" });

  const narrow = await open("./Showcase.tsx", {
    width: 600,
    height: 640,
    platform: "macos",
  });
  await narrow.waitFor("id:showcase");

  await narrow.press("label:Open release highlights page 1");
  await narrow.waitFor("id:highlights-dialog");
  const narrowHighlights = narrow.layout("id:highlights-dialog")!;
  expect(narrowHighlights.x).toBeGreaterThanOrEqual(0);
  expect(narrowHighlights.x + narrowHighlights.width).toBeLessThanOrEqual(600);
  expect(narrow.shows("label:Got it, close what's new")).toBe(true);
  await narrow.press("label:Got it, close what's new");
  await narrow.waitFor("id:highlights-dialog", { state: "gone" });

  await narrow.press("label:Fork dialog: default");
  await narrow.waitFor("id:session-fork-dialog");
  const narrowFork = narrow.layout("id:session-fork-dialog")!;
  expect(narrowFork.x).toBeGreaterThanOrEqual(0);
  expect(narrowFork.x + narrowFork.width).toBeLessThanOrEqual(600);
  expect(narrow.shows("label:Create fork")).toBe(true);
}, 120000);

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

test("highlights dialog pages, closes on the last page and records hide version", async () => {
  const app = await open("./Showcase.tsx", {
    width: 1280,
    height: 800,
    platform: "macos",
  });
  await app.waitFor("id:showcase");
  await app.press("label:Open release highlights page 1");
  await app.waitFor("id:highlights-dialog");
  expect(contains(app, "1/4")).toBe(true);
  await app.keyboard.press("right");
  await app.waitUntil(() => contains(app, "2/4"));
  await app.keyboard.press("left");
  await app.waitUntil(() => contains(app, "1/4"));
  await app.press("label:Next page");
  await app.waitUntil(() => contains(app, "2/4"));
  await app.press("label:Go to page 4");
  await app.waitUntil(() => contains(app, "4/4"));
  expect(app.enabled("label:Next page")).toBe(false);
  await app.press("label:Got it, close what's new");
  await app.waitFor("id:highlights-dialog", { state: "gone" });
  await app.press("label:Open release highlights page 1");
  await app.waitFor("id:highlights-dialog");
  await app.keyboard.press("escape");
  await app.waitFor("id:highlights-dialog", { state: "gone" });
  await app.press("label:Open release highlights page 1");
  await app.waitFor("id:highlights-dialog");
  await app.press("label:Don't show v0.5.0 again");
  await app.waitFor("id:highlights-dialog", { state: "gone" });
  await app.waitUntil(() => contains(app, "[!] Do not show again checked"));
}, 120000);

test("commit box submits with undo and keeps failures visible", async () => {
  const app = await open("./Showcase.tsx", {
    width: 1280,
    height: 800,
    platform: "macos",
  });
  await app.waitFor("id:showcase");
  await app.press("label:Commit box: ready to commit");
  await app.press("label:Commit");
  await app.waitUntil(() => contains(app, "committed abc1234"));
  await app.press("label:Undo commit");
  await app.waitUntil(() => contains(app, "Undo expired"));
  await app.press("label:Commit box: ready to commit");
  await app.press("label:Toggle commit outcome");
  await app.press("label:Commit");
  await app.waitUntil(() =>
    contains(app, "pre-commit hook 失败：cargo fmt --check"),
  );
  expect(app.value("label:Commit message")).toBe("fix(ui): add P2 project components");
}, 120000);

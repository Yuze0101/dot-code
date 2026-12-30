import { expect, open, test } from "nsh/test";
import { Daemon } from "dot-code-native";

test("running turn shows compact working preview and can expand", async () => {
  const control = new Daemon();
  await control.connect();
  const created = JSON.parse(
    await control.request(
      JSON.stringify({
        method: "create_session",
        cwd: "/tmp",
        title: "Running preview fixture",
      }),
    ),
  ) as { snapshot: { session_id: string } };
  const sid = created.snapshot.session_id;
  const anchor = "turn-__start";

  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });

  const publish = (event: Record<string, any>) =>
    control.request(
      JSON.stringify({ method: "publish_event", session_id: sid, event }),
    );

  await publish({ type: "agent", event: { TurnStarted: { started_at_ms: Date.now() } } });
  await publish({ type: "agent", event: { ReasoningDelta: { delta: "first line\nsecond line\nlatest thought" } } });
  await publish({
    type: "agent",
    event: {
      ToolStarted: {
        call_id: "c1",
        tool: "bash",
        action: "eval",
        description: "List files",
        code: "echo hi",
        editing: [],
      },
    },
  });

  await app.waitUntil(() => app.shows("id:worked-preview-" + anchor), { timeout: 8000 });
  await app.waitUntil(() => app.texts().some((t) => t.includes("List files")), { timeout: 8000 });
  expect(app.accessibility("id:worked-toggle-" + anchor + "-trigger")!.expanded).toBe(false);
  const texts = () => app.texts().join("");
  expect(texts()).toContain("Working for");
  // Compact view previews the description and the last two reasoning lines
  // instead of expanding the full activity trace.
  expect(texts()).toContain("· List files");
  expect(texts()).toContain("running 1 shell command");
  expect(texts()).toContain("∴ second line");
  expect(texts()).toContain("latest thought");
  expect(texts()).not.toContain("first line");
  expect(texts()).not.toContain("Ran 1 command");

  // Clicking the compact preview (like the TUI's compact turn) expands the
  // full work items and hides the preview.
  await app.press("id:worked-preview-toggle-" + anchor);
  await app.waitUntil(() => !app.shows("id:worked-preview-" + anchor), { timeout: 5000 });
  expect(app.accessibility("id:worked-toggle-" + anchor + "-trigger")!.expanded).toBe(true);
  expect(app.shows("id:worked-reasoning-reasoning-1")).toBe(true);

  // A streaming delta must keep the manual expansion (it must not reset the
  // open state / remount the work items).
  await publish({
    type: "agent",
    event: { ReasoningDelta: { delta: "follow-up thought" } },
  });
  await app.waitUntil(
    () => app.texts().join("").includes("follow-up thought"),
    { timeout: 8000 },
  );
  expect(app.shows("id:worked-preview-" + anchor)).toBe(false);
  expect(app.accessibility("id:worked-toggle-" + anchor + "-trigger")!.expanded).toBe(true);

  // The streaming reasoning block keeps its own open state across deltas: a
  // collapsed panel must stay collapsed while its text grows (no remount).
  const reasoningId = "worked-reasoning-reasoning-3";
  await app.waitFor("id:" + reasoningId + "-header", { timeout: 5000 });
  expect(app.accessibility("id:" + reasoningId + "-header")!.expanded).toBe(true);
  await app.press("id:" + reasoningId + "-header");
  await app.waitUntil(
    () => app.accessibility("id:" + reasoningId + "-header")!.expanded === false,
    { timeout: 5000 },
  );
  await publish({
    type: "agent",
    event: { ReasoningDelta: { delta: " more thought" } },
  });
  // Give the event pump time to fold the delta; a remounted panel would have
  // jumped back to its streaming defaultOpen=true state.
  await app.wait(400);
  expect(app.accessibility("id:" + reasoningId + "-header")!.expanded).toBe(false);
  // Expanding the same panel reveals the appended text in place.
  await app.press("id:" + reasoningId + "-header");
  await app.waitUntil(
    () => app.texts().join("").includes("more thought"),
    { timeout: 5000 },
  );
  expect(app.accessibility("id:" + reasoningId + "-header")!.expanded).toBe(true);

  // Collapsing via the header restores the compact preview.
  await app.press("id:worked-toggle-" + anchor + "-trigger");
  await app.waitFor("id:worked-preview-" + anchor, { timeout: 5000 });
  expect(app.accessibility("id:worked-toggle-" + anchor + "-trigger")!.expanded).toBe(false);

  // Finishing mirrors TUI `TurnView::finish`: live expansion is dropped and a
  // successful turn lands collapsed under the Worked header.
  await publish({
    type: "agent",
    event: {
      ToolFinished: {
        call_id: "c1",
        tool: "bash",
        action: "eval",
        status: 0,
        duration_ms: 10,
        output_path: "",
        output_preview: "ok",
        bindings: [],
        table: null,
        conflict: false,
        edits: [],
      },
    },
  });
  await publish({ type: "agent", event: { TurnFinished: { status: "completed" } } });
  await app.waitUntil(() => app.texts().join("").includes("Worked"), { timeout: 8000 });
  await app.waitUntil(() => !app.shows("id:worked-preview-" + anchor), { timeout: 5000 });
  expect(app.accessibility("id:worked-toggle-" + anchor + "-trigger")!.expanded).toBe(false);

  // The completed turn can be re-opened from its Worked header.
  await app.press("id:worked-toggle-" + anchor + "-trigger");
  await app.waitUntil(() => app.shows("id:worked-reasoning-reasoning-1"), { timeout: 5000 });
  expect(app.accessibility("id:worked-toggle-" + anchor + "-trigger")!.expanded).toBe(true);
});

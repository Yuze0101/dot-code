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
  const anchor = "turn-__start-reasoning-1";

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

  // Manual expansion reveals the full work items and hides the compact preview.
  await app.press("id:worked-toggle-" + anchor + "-trigger");
  await app.waitUntil(() => !app.shows("id:worked-preview-" + anchor), { timeout: 5000 });
  expect(app.accessibility("id:worked-toggle-" + anchor + "-trigger")!.expanded).toBe(true);
  expect(app.shows("id:worked-reasoning-reasoning-1")).toBe(true);
});

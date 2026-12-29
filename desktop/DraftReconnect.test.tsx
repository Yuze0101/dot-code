import { expect, open, test } from "nsh/test";
import { Daemon } from "dot-code-native";

test("a draft survives a daemon restart without switching threads", async () => {
  const control = new Daemon();
  await control.connect();
  // Ensure a saved thread exists, so a plain bootstrap would open it instead of
  // keeping the draft the user is editing.
  await control.openOrCreate("/tmp", "existing thread");
  const beforeIds = new Set(
    (JSON.parse(await control.listSessions()) as { id: string }[]).map((item) => item.id),
  );

  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await app.press("id:new-session");
  const isDraftTitle = () =>
    app.value("id:session-title") === "New session" || app.texts().includes("New session");
  await app.waitUntil(isDraftTitle, { timeout: 10000 });
  await app.type("id:composer-input", "draft survives restart");
  expect(app.accessibility("id:composer-send")!.disabled).toBe(false);

  await control.request(JSON.stringify({ method: "shutdown" }));
  await app.waitUntil(() => !app.texts().includes("Connected"), { timeout: 10000 });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 25000 });

  // Still on the same unsaved draft with its text intact.
  expect(isDraftTitle()).toBe(true);
  expect(app.texts()).toContain("What are we building?");
  expect(app.accessibility("id:composer-send")!.disabled).toBe(false);

  await app.press("id:composer-send");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("draft survives restart")),
    { timeout: 10000 },
  );
  expect(beforeIds.size).toBeGreaterThan(0);
});

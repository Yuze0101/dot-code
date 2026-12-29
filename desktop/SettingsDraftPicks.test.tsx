import { expect, open, test } from "nsh/test";
import { Daemon } from "dot-code-native";
import { DRAFT_PICKS_KEY } from "./src/store/settings";

interface CatalogEntry {
  id: string;
  display_name?: string | null;
  reasoning_efforts?: string[] | null;
}

async function openModelsSettings(picks: Record<string, string | null>) {
  const app = await open("./App.tsx", {
    width: 1440,
    height: 900,
    platform: "linux",
    storage: { [DRAFT_PICKS_KEY]: JSON.stringify(picks) },
  });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await app.press("id:open-settings");
  await app.waitFor("id:settings-page", { timeout: 5000 });
  await app.press("id:settings-nav-item-models");
  await app.waitFor("id:settings-default-model-label", { timeout: 5000 });
  return app;
}

test("settings shows the remembered draft picks and remembers a change", async () => {
  const control = new Daemon();
  await control.connect();
  const catalog = JSON.parse(await control.listModels()) as CatalogEntry[];
  expect(catalog.length).toBeGreaterThan(0);
  const target = catalog[0]!;
  const targetLabel = target.display_name || target.id;
  const effort = target.reasoning_efforts?.[0] ?? "low";

  const app = await openModelsSettings({
    model: target.id,
    effort,
    tool: "sql",
    contextWindow: "200000",
  });
  expect(app.texts("id:settings-default-model-label")[0]).toBe(targetLabel);
  expect(app.texts("id:settings-default-effort-label")[0]).toBe(effort);
  expect(app.texts("id:settings-default-tool-label")[0]).toBe("sql");
  expect(app.texts("id:settings-default-window-label")[0]).toBe("200k");

  // Changing a pick in Settings is persisted right away.
  await app.press("id:settings-default-tool");
  await app.waitFor("text:javascript", { timeout: 3000 });
  await app.press("text:javascript");
  await app.waitUntil(
    () => app.texts("id:settings-default-tool-label")[0] === "javascript",
    { timeout: 3000 },
  );
  await app.waitUntil(
    () => JSON.parse(app.storage()[DRAFT_PICKS_KEY] ?? "{}").tool === "javascript",
    { timeout: 3000 },
  );
});

test("settings shows defaults for draft picks the catalog no longer offers", async () => {
  const control = new Daemon();
  await control.connect();
  const catalog = JSON.parse(await control.listModels()) as CatalogEntry[];
  // A model that is still offered but does not support the remembered effort.
  const strict = catalog.find(
    (item) => item.reasoning_efforts && item.reasoning_efforts.length > 0,
  );
  expect(strict).toBeTruthy();
  // Every catalog model may offer every default level, so fall back to a level
  // no model offers; either way it is not in this model's list.
  const unsupported =
    ["low", "medium", "high", "xhigh", "max"].find(
      (level) => !strict!.reasoning_efforts!.includes(level),
    ) ?? "ultra";

  const app = await openModelsSettings({
    model: strict!.id,
    effort: unsupported!,
    tool: "vim",
    contextWindow: "abc",
  });
  // Model kept, but the effort it does not offer falls back to "Default".
  expect(app.texts("id:settings-default-model-label")[0]).toBe(
    strict!.display_name || strict!.id,
  );
  expect(app.texts("id:settings-default-effort-label")[0]).toBe("Default");
  expect(app.texts("id:settings-default-tool-label")[0]).toBe("Daemon default");
  expect(app.texts("id:settings-default-window-label")[0]).toBe("Default");
});

test("settings falls back to the daemon default model when the pick is gone", async () => {
  const app = await openModelsSettings({
    model: "model-that-is-gone",
    effort: null,
    tool: null,
    contextWindow: null,
  });
  expect(app.texts("id:settings-default-model-label")[0]).toBe("Daemon default");
  expect(app.texts("id:settings-default-effort-label")[0]).toBe("Default");
  expect(app.texts("id:settings-default-tool-label")[0]).toBe("Daemon default");
  expect(app.texts("id:settings-default-window-label")[0]).toBe("Default");
});

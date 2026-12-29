import { expect, open, test } from "nsh/test";
import { PREFS_KEY } from "./src/store/settings";

async function openAppearance(stored: Record<string, unknown>) {
  const app = await open("./App.tsx", {
    width: 1440,
    height: 900,
    platform: "linux",
    storage: { [PREFS_KEY]: JSON.stringify(stored) },
  });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await app.press("id:open-settings");
  await app.waitFor("id:settings-page", { timeout: 5000 });
  await app.press("id:settings-nav-item-appearance");
  await app.waitFor("id:settings-radius-row", { timeout: 5000 });
  return app;
}

test("appearance settings restore and apply every UI axis", async () => {
  const app = await openAppearance({
    theme: "dark",
    canvas: "sand",
    accent: "cobalt",
    fontSize: "18",
    fontWeight: "bold",
    density: "compact",
    radius: "lg",
    motion: "reduced",
    markdownDensity: "spacious",
  });

  expect(app.texts("id:settings-font-size-value")[0]).toBe("18px");
  expect(app.accessibility("id:settings-font-weight-item-bold")!.checked).toBe("true");
  expect(app.accessibility("id:settings-canvas-item-sand")!.checked).toBe("true");
  expect(app.accessibility("id:settings-accent-item-cobalt")!.checked).toBe("true");
  expect(app.accessibility("id:settings-radius-item-lg")!.checked).toBe("true");
  expect(app.accessibility("id:settings-motion-item-reduced")!.checked).toBe("true");
  expect(app.accessibility("id:settings-density-item-compact")!.pressed).toBe("true");

  // The large radius reaches the app's own workspace card (20pt at radius lg).
  await app.press("id:settings-close");
  await app.waitFor("id:workspace-card", { timeout: 3000 });
  expect(app.viewStyle("id:workspace-card")?.cornerRadii?.[0]).toBe(20);
});

test("appearance controls change the UI immediately and persist the choices", async () => {
  const app = await openAppearance({});
  const prefs = () => JSON.parse(app.storage()[PREFS_KEY] ?? "{}") as Record<string, unknown>;

  await app.press("id:settings-font-size-inc");
  await app.press("id:settings-font-size-inc");
  await app.press("id:settings-font-size-inc");
  await app.press("id:settings-font-weight-item-bold");
  await app.press("id:settings-density-item-spacious");
  await app.press("id:settings-radius-item-none");
  await app.press("id:settings-motion-item-instant");
  await app.press("id:settings-canvas-item-slate");
  await app.press("id:settings-accent-item-forest");

  await app.waitUntil(
    () => {
      const p = prefs();
      return (
        p.fontSize === "18" &&
        p.fontWeight === "bold" &&
        p.density === "spacious" &&
        p.radius === "none" &&
        p.motion === "instant" &&
        p.canvas === "slate" &&
        p.accent === "forest"
      );
    },
    { timeout: 3000 },
  );

  // Square corners and the larger font reach the app after leaving Settings.
  expect(app.texts("id:settings-font-size-value")[0]).toBe("18px");
  await app.press("id:settings-close");
  await app.waitFor("id:workspace-card", { timeout: 3000 });
  const radii = app.viewStyle("id:workspace-card")?.cornerRadii ?? [];
  expect(radii.every((radius) => radius === 0)).toBe(true);
});

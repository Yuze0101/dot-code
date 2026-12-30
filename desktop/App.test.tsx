import { expect, open, test } from "nsh/test";
import type { LayoutFrame, LayoutTreeNode } from "nsh/test";
import { Daemon } from "dot-code-native";

function frameOf(nodes: LayoutTreeNode[], testID: string): LayoutFrame | null {
  for (const node of nodes) {
    if (node.testID === testID) return node.frame;
    const hit = frameOf(node.children, testID);
    if (hit) return hit;
  }
  return null;
}

test("desktop shell connects to the daemon and renders the workspace", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  expect(app.texts()).not.toContain("dot-code");
  expect(app.shows("id:sidebar-toggle")).toBe(true);
  expect(frameOf(app.layoutTree(), "sidebar") !== null).toBe(true);
  expect(frameOf(app.layoutTree(), "workspace-split") !== null).toBe(true);
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  expect(app.texts()).toContain("Changes");
  expect(app.shows("id:new-session")).toBe(true);
  // Start from a fresh empty session so the test does not depend on the
  // daemon home's prior contents.
  await app.press("id:new-session");
  await app.waitUntil(() => app.texts().includes("What are we building?"), { timeout: 10000 });
  expect(app.texts()).toContain("Explain this repository");
  expect(app.shows("id:files-filter")).toBe(true);
  await app.press("id:toggle-workbench");
  await app.waitUntil(() => !app.texts().includes("Changes"), { timeout: 3000 });
  await app.press("id:toggle-workbench");
  await app.waitUntil(() => app.texts().includes("Changes"), { timeout: 3000 });
});

test("sidebar collapses, hover-peeks as an overlay and pins open on click", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  expect(app.shows("id:sidebar-panel")).toBe(true);
  const pinnedWidth = app.layout("id:workspace-split")!.width;

  // Clicking the toggle collapses the sidebar and gives the space to the workspace.
  await app.press("id:sidebar-toggle");
  await app.waitUntil(() => !app.shows("id:sidebar-panel"), { timeout: 3000 });
  const collapsedWidth = app.layout("id:workspace-split")!.width;
  expect(collapsedWidth).toBeGreaterThan(pinnedWidth + 100);

  // Hovering the toggle peeks the sidebar as an overlay without resizing the workspace.
  await app.hover("id:sidebar-toggle");
  await app.waitFor("id:sidebar-panel", { timeout: 3000 });
  expect(app.layout("id:workspace-split")!.width).toBeCloseTo(collapsedWidth, 0);
  expect(app.shows("id:new-session")).toBe(true);
  await app.hover("id:workspace-split");
  await app.waitUntil(() => !app.shows("id:sidebar-panel"), { timeout: 3000 });

  // Hover + click pins it open; moving the pointer away keeps it pinned.
  await app.hover("id:sidebar-toggle");
  await app.waitFor("id:sidebar-panel", { timeout: 3000 });
  await app.press("id:sidebar-toggle");
  await app.hover("id:workspace-split");
  await app.wait(100);
  expect(app.shows("id:sidebar-panel")).toBe(true);
  expect(app.layout("id:workspace-split")!.width).toBeCloseTo(pinnedWidth, 0);

  // Clicking again collapses it.
  await app.press("id:sidebar-toggle");
  await app.waitUntil(() => !app.shows("id:sidebar-panel"), { timeout: 3000 });
});

test("the workbench resizes by dragging its divider", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  const before = frameOf(app.layoutTree(), "workspace-split-second");
  expect(before !== null).toBe(true);
  const startWidth = before!.width;
  await app.drag("id:workspace-split-divider", { x: -60 });
  await app.waitUntil(
    () => {
      const now = frameOf(app.layoutTree(), "workspace-split-second");
      return !!now && now.width > startWidth + 30;
    },
    { timeout: 5000 },
  );
  const after = frameOf(app.layoutTree(), "workspace-split-second");
  expect(after!.width).toBeGreaterThan(startWidth + 30);
});

test("reconnects after the daemon restarts", async () => {
  // Make sure a saved session exists so the app attaches (and runs its event pump).
  const control = new Daemon();
  await control.connect();
  await control.request(
    JSON.stringify({ method: "open_or_create_session", cwd: "/tmp" }),
  );

  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await control.request(JSON.stringify({ method: "shutdown" }));

  await app.waitUntil(() => !app.texts().includes("Connected"), { timeout: 10000 });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 25000 });
});

test("the new session action opens an empty conversation", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await app.press("id:new-session");
  await app.waitUntil(() => app.texts().includes("What are we building?"), { timeout: 10000 });
});

test("the command palette opens from the keyboard and runs commands", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await app.keyboard.press("mod+k");
  await app.waitFor("id:command-palette", { timeout: 3000 });
  expect(app.texts()).toContain("Refresh threads");
  expect(app.texts()).toContain("Toggle light / dark");
  expect(app.texts()).toContain("Archive current thread");
  await app.press("id:command-palette-close");
  await app.waitUntil(() => !app.shows("id:command-palette"), { timeout: 3000 });
});

test("the inspector switches between files, changes, context and jobs", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  expect(app.shows("id:files-filter")).toBe(true);
  await app.press("id:workbench-tabs-tab-changes");
  await app.waitUntil(() => app.texts().includes("No changes yet"), { timeout: 3000 });
  await app.press("id:workbench-tabs-tab-context");
  await app.waitUntil(() => app.texts().includes("Used / window"), { timeout: 3000 });
  expect(app.texts()).toContain("Clear context");
  expect(app.texts()).toContain("Input tokens");
  expect(app.texts()).toContain("Context items");
  await app.press("id:workbench-tabs-tab-jobs");
  await app.waitUntil(() => app.texts().includes("No jobs yet"), { timeout: 3000 });
  await app.press("id:workbench-tabs-tab-files");
  await app.waitUntil(() => app.shows("id:files-filter"), { timeout: 3000 });
});

test("the inspector remembers its tab, width and open state", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  const startWidth = frameOf(app.layoutTree(), "workspace-split-second")!.width;
  await app.drag("id:workspace-split-divider", { x: -60 });
  await app.waitUntil(
    () => frameOf(app.layoutTree(), "workspace-split-second")!.width > startWidth + 30,
    { timeout: 5000 },
  );
  const resized = Math.round(frameOf(app.layoutTree(), "workspace-split-second")!.width);
  await app.press("id:workbench-tabs-tab-context");
  await app.waitUntil(() => app.texts().includes("Used / window"), { timeout: 3000 });
  await app.waitUntil(
    () => !!app.storage()["dot-code.desktop.inspector"],
    { timeout: 3000 },
  );
  const stored = JSON.parse(app.storage()["dot-code.desktop.inspector"]!);
  expect(stored.tab).toBe("context");
  expect(stored.width).toBeGreaterThanOrEqual(resized - 8);
  expect(stored.width).toBeLessThanOrEqual(resized + 8);

  const reopened = await open("./App.tsx", {
    width: 1440,
    height: 900,
    platform: "linux",
    storage: { "dot-code.desktop.inspector": JSON.stringify(stored) },
  });
  await reopened.waitUntil(() => reopened.texts().includes("Used / window"), { timeout: 20000 });
  expect(Math.abs(frameOf(reopened.layoutTree(), "workspace-split-second")!.width - stored.width)).toBeLessThanOrEqual(2);
  await reopened.press("id:workbench-close");
  await reopened.waitUntil(() => !reopened.texts().includes("Used / window"), { timeout: 3000 });
});

test("files filter is available in the inspector", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  expect(app.shows("id:files-filter")).toBe(true);
  await app.waitUntil(() => app.shows("id:file-tree"), { timeout: 5000 });
});




test("sidebar search opens the global palette without a titlebar search", async () => {
  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  expect(app.shows("id:global-search")).toBe(true);
  expect(app.shows("id:open-palette")).toBe(false);
  await app.press("id:global-search");
  await app.waitFor("id:command-palette", { timeout: 3000 });
  expect(app.texts()).toContain("Refresh threads");
  await app.press("id:command-palette-close");
  await app.waitUntil(() => !app.shows("id:command-palette"), { timeout: 3000 });
});

test("composer context meter shows details on hover without a header meter", async () => {
  const control = new Daemon();
  await control.connect();
  for (const item of JSON.parse(await control.listSessions()) as { id: string }[]) {
    await control.request(
      JSON.stringify({ method: "remove_session", session_id: item.id }),
    );
  }
  await control.request(
    JSON.stringify({ method: "open_or_create_session", cwd: "/tmp" }),
  );
  const [saved] = JSON.parse(await control.listSessions()) as { id: string }[];
  await control.request(
    JSON.stringify({ method: "set_context_window", session_id: saved.id, window: 100000 }),
  );

  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  expect(app.shows("id:token-meter")).toBe(false);
  expect(app.shows("id:composer-context-trigger")).toBe(true);
  expect(app.shows("id:composer-context-counts")).toBe(false);
  await app.hover("id:composer-context-trigger");
  await app.waitFor("id:composer-context-body", { timeout: 3000 });
  expect(app.texts()).toContain("Context Usage");
  expect(app.texts()).toContain("System");
});


test("the context inspector overrides the context window", async () => {
  const control = new Daemon();
  await control.connect();
  for (const item of JSON.parse(await control.listSessions()) as { id: string }[]) {
    await control.request(JSON.stringify({ method: "remove_session", session_id: item.id }));
  }
  await control.request(JSON.stringify({ method: "open_or_create_session", cwd: "/tmp" }));
  const [saved] = JSON.parse(await control.listSessions()) as { id: string }[];
  await control.request(
    JSON.stringify({ method: "set_context_window", session_id: saved.id, window: 100000 }),
  );

  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await app.press("id:workbench-tabs-tab-context");
  await app.waitUntil(() => app.texts().includes("Used / window"), { timeout: 3000 });
  await app.waitFor("id:context-window-trigger", { timeout: 3000 });
  expect(app.texts("id:context-window-trigger")).toContain("100k");
  await app.press("id:context-window-trigger");
  await app.waitFor("id:context-window-menu-window-200000", { timeout: 3000 });
  await app.press("id:context-window-menu-window-200000");
  await app.waitUntil(
    () => app.texts("id:context-window-trigger").includes("200k"),
    { timeout: 3000 },
  );
  let override: number | null | undefined;
  for (let i = 0; i < 30; i += 1) {
    await app.wait(100);
    const list = JSON.parse(await control.listSessions()) as Array<{
      id: string;
      context_window_override?: number | null;
    }>;
    override = list.find((item) => item.id === saved.id)?.context_window_override;
    if (override === 200000) break;
  }
  expect(override).toBe(200000);
});
test("sidebar row shortcuts pin and archive threads without opening them", async () => {
  const control = new Daemon();
  await control.connect();
  for (const item of JSON.parse(await control.listSessions()) as { id: string }[]) {
    await control.request(
      JSON.stringify({ method: "remove_session", session_id: item.id }),
    );
  }
  await control.request(JSON.stringify({ method: "open_or_create_session", cwd: "/tmp" }));
  const [saved] = JSON.parse(await control.listSessions()) as { id: string }[];
  await control.request(
    JSON.stringify({ method: "rename", session_id: saved.id, title: "Keep me" }),
  );

  const app = await open("./App.tsx", {
    width: 1440,
    height: 900,
    platform: "linux",
    storage: { "dot-code.pinned-sessions": JSON.stringify([saved.id]) },
  });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await app.waitUntil(() => app.texts().includes("Pinned"), { timeout: 5000 });
  // Row actions only appear while the thread row is hovered.
  expect(app.shows("id:session-pin-" + saved.id)).toBe(false);
  expect(app.shows("id:session-archive-" + saved.id)).toBe(false);
  const pinnedRow = "session-group-pinned-item-" + saved.id;
  const rowHeight = app.layout("id:" + pinnedRow)!.height;
  await app.hover("id:" + pinnedRow);
  await app.waitFor("id:session-pin-" + saved.id, { timeout: 3000 });
  expect(app.shows("id:session-archive-" + saved.id)).toBe(true);
  expect(app.layout("id:" + pinnedRow)!.height).toBe(rowHeight);
  // Unpin: the Pinned group disappears and the id leaves storage.
  await app.press("id:session-pin-" + saved.id);
  await app.waitUntil(() => !app.texts().includes("Pinned"), { timeout: 3000 });
  await app.waitUntil(() => app.storage()["dot-code.pinned-sessions"] === "[]", {
    timeout: 3000,
  });
  // Archive: hover the row in its project group, then archive it.
  await app.hover("id:session-group-tmp-item-" + saved.id);
  await app.waitFor("id:session-archive-" + saved.id, { timeout: 3000 });
  await app.press("id:session-archive-" + saved.id);
  await app.waitUntil(() => !app.shows("id:session-archive-" + saved.id), { timeout: 3000 });
  await app.waitUntil(() => app.texts().includes("No threads yet"), { timeout: 3000 });
  const archived = JSON.parse(await control.listSessions()) as { archived?: boolean }[];
  expect(archived[0]?.archived).toBe(true);
});

test("thread row context menu pins, renames, archives and deletes", async () => {
  const control = new Daemon();
  await control.connect();
  for (const item of JSON.parse(await control.listSessions()) as { id: string }[]) {
    await control.request(
      JSON.stringify({ method: "remove_session", session_id: item.id }),
    );
  }
  await control.request(JSON.stringify({ method: "open_or_create_session", cwd: "/tmp" }));
  const [saved] = JSON.parse(await control.listSessions()) as { id: string }[];
  await control.request(
    JSON.stringify({ method: "rename", session_id: saved.id, title: "Context target" }),
  );

  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await app.waitUntil(() => app.texts().includes("Context target"), { timeout: 5000 });

  const menu = "session-menu-" + saved.id;
  const todayRow = "session-group-tmp-item-" + saved.id;

  // Right click opens the thread menu with all four actions.
  await app.rightClick("id:" + todayRow);
  await app.waitFor("id:" + menu + "-pin", { timeout: 3000 });
  for (const label of ["Pin thread", "Rename thread", "Archive thread", "Delete thread"]) {
    expect(app.texts()).toContain(label);
  }
  await app.press("id:" + menu + "-pin");
  await app.waitUntil(() => app.texts().includes("Pinned"), { timeout: 3000 });

  // Rename from the context menu opens the dialog and saves a new title.
  const pinnedRow = "session-group-pinned-item-" + saved.id;
  await app.rightClick("id:" + pinnedRow);
  await app.waitFor("id:" + menu + "-rename", { timeout: 3000 });
  await app.press("id:" + menu + "-rename");
  await app.waitFor("id:rename-dialog", { timeout: 3000 });
  await app.type("id:rename-input", "Renamed thread");
  await app.press("id:rename-save");
  await app.waitUntil(() => app.texts().includes("Renamed thread"), { timeout: 5000 });
  let renamed = "";
  for (let i = 0; i < 20; i += 1) {
    await app.wait(50);
    const list = JSON.parse(await control.listSessions()) as { id: string; title: string }[];
    renamed = list.find((item) => item.id === saved.id)?.title ?? "";
    if (renamed === "Renamed thread") break;
  }
  expect(renamed).toBe("Renamed thread");

  // Archive from the context menu removes it from the active list.
  await app.rightClick("id:" + pinnedRow);
  await app.waitFor("id:" + menu + "-archive", { timeout: 3000 });
  await app.press("id:" + menu + "-archive");
  await app.waitUntil(() => !app.shows("id:" + pinnedRow), { timeout: 5000 });
  let archived = false;
  for (let i = 0; i < 20; i += 1) {
    await app.wait(50);
    const list = JSON.parse(await control.listSessions()) as { id: string; archived?: boolean }[];
    archived = list.find((item) => item.id === saved.id)?.archived === true;
    if (archived) break;
  }
  expect(archived).toBe(true);

  // Show archived, delete it from its context menu.
  await app.waitFor("id:toggle-archived", { timeout: 3000 });
  await app.press("id:toggle-archived");
  await app.waitFor("id:archived-nav-item-" + saved.id, { timeout: 3000 });
  await app.rightClick("id:archived-nav-item-" + saved.id);
  await app.waitFor("id:" + menu + "-delete", { timeout: 3000 });
  await app.press("id:" + menu + "-delete");
  await app.waitFor("id:delete-confirm-confirm", { timeout: 3000 });
  await app.press("id:delete-confirm-confirm");
  let remaining = -1;
  for (let i = 0; i < 30; i += 1) {
    await app.wait(100);
    remaining = (JSON.parse(await control.listSessions()) as { id: string }[]).length;
    if (remaining === 0) break;
  }
  expect(remaining).toBe(0);
});

test("a thread context menu stays open across the draft list poll", async () => {
  const control = new Daemon();
  await control.connect();
  for (const item of JSON.parse(await control.listSessions()) as { id: string }[]) {
    await control.request(
      JSON.stringify({ method: "remove_session", session_id: item.id }),
    );
  }
  await control.request(JSON.stringify({ method: "open_or_create_session", cwd: "/tmp" }));
  const [saved] = JSON.parse(await control.listSessions()) as { id: string }[];
  await control.request(
    JSON.stringify({ method: "rename", session_id: saved.id, title: "Poll target" }),
  );

  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await app.waitUntil(() => app.texts().includes("Poll target"), { timeout: 5000 });

  // On an unsaved draft the store probes list_sessions every 1.2s. The probe
  // returns identical records; opening a row menu must survive those ticks.
  await app.press("id:new-session");
  await app.waitUntil(() => app.texts().includes("What are we building?"), { timeout: 10000 });
  const row = "session-group-tmp-item-" + saved.id;
  const menu = "session-menu-" + saved.id;
  await app.rightClick("id:" + row);
  await app.waitFor("id:" + menu + "-pin", { timeout: 3000 });
  await app.wait(1800);
  expect(app.shows("id:" + menu + "-pin")).toBe(true);
  expect(app.texts()).toContain("Pin thread");
});

test("projects can be added, renamed, opened for new threads and removed", async () => {
  const control = new Daemon();
  await control.connect();
  // Use an existing repository folder that no other test opens as a session cwd.
  const folder = "/home/nevermore/Code/dot-code/docs";
  let created: { id: string; cwd: string } | undefined;

  try {
    const rawProjects = JSON.parse(
      await control.request(JSON.stringify({ method: "list_projects" })),
    ) as { projects?: { id: string }[] };
    for (const project of rawProjects.projects ?? []) {
      await control.request(JSON.stringify({ method: "remove_project", id: project.id }));
    }

    const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
    await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });

    // Add a project through the sidebar dialog.
    await app.press("id:add-project");
    await app.waitFor("id:add-project-dialog", { timeout: 3000 });
    await app.type("id:add-project-path", folder);
    await app.press("id:add-project-submit");

    let projectId = "";
    for (let i = 0; i < 30; i += 1) {
      await app.wait(100);
      const list = JSON.parse(
        await control.request(JSON.stringify({ method: "list_projects" })),
      ) as { projects?: { id: string; name: string; path: string }[] };
      const project = list.projects?.[0];
      if (project) {
        projectId = project.id;
        break;
      }
    }
    expect(projectId).not.toBe("");
    await app.waitFor("id:project-header-" + projectId, { timeout: 5000 });

    // Rename it from the project context menu.
    await app.rightClick("id:project-header-" + projectId);
    await app.waitFor("id:project-menu-" + projectId + "-rename", { timeout: 3000 });
    await app.press("id:project-menu-" + projectId + "-rename");
    await app.waitFor("id:rename-project-dialog", { timeout: 3000 });
    await app.type("id:rename-project-input", "Scratch");
    await app.press("id:rename-project-save");
    await app.waitUntil(() => app.texts().includes("Scratch"), { timeout: 5000 });

    // Hovering the project header reveals the new-thread action, which opens
    // an unsaved draft in the project folder.
    await app.hover("id:project-header-" + projectId);
    await app.waitFor("id:project-new-thread-" + projectId, { timeout: 3000 });
    await app.press("id:project-new-thread-" + projectId);
    await app.waitUntil(() => app.texts().includes("What are we building?"), { timeout: 10000 });

    // Create a saved thread in the project folder through the daemon API so
    // the test does not send a message to a real model.
    await control.request(JSON.stringify({ method: "open_or_create_session", cwd: folder }));
    const sessions = JSON.parse(await control.listSessions()) as Array<{
      id: string;
      cwd: string;
    }>;
    created = sessions.find((session) => session.cwd === folder);
    expect(created?.cwd).toBe(folder);

    // Removing the project keeps the folder and its threads.
    await app.rightClick("id:project-header-" + projectId);
    await app.waitFor("id:project-menu-" + projectId + "-remove", { timeout: 3000 });
    await app.press("id:project-menu-" + projectId + "-remove");
    await app.waitFor("id:remove-project-dialog", { timeout: 3000 });
    await app.press("id:remove-project-dialog-confirm");
    let remaining = -1;
    for (let i = 0; i < 30; i += 1) {
      await app.wait(100);
      const list = JSON.parse(
        await control.request(JSON.stringify({ method: "list_projects" })),
      ) as { projects?: unknown[] };
      remaining = list.projects?.length ?? 0;
      if (remaining === 0) break;
    }
    expect(remaining).toBe(0);
    expect(
      (JSON.parse(await control.listSessions()) as { id: string }[]).some(
        (item) => item.id === created!.id,
      ),
    ).toBe(true);
  } finally {
    if (created) {
      await control.request(
        JSON.stringify({ method: "close_session", session_id: created.id }),
      );
      await control.request(
        JSON.stringify({ method: "remove_session", session_id: created.id }),
      );
    }
    const list = JSON.parse(
      await control.request(JSON.stringify({ method: "list_projects" })),
    ) as { projects?: { id: string }[] };
    for (const project of list.projects ?? []) {
      await control.request(JSON.stringify({ method: "remove_project", id: project.id }));
    }
  }
});

test("a new thread stays a local draft and creates no session on disk", async () => {
  const control = new Daemon();
  await control.connect();
  // Start from a clean home so no reusable empty session exists.
  for (const item of JSON.parse(await control.listSessions()) as { id: string }[]) {
    await control.request(
      JSON.stringify({ method: "remove_session", session_id: item.id }),
    );
  }
  const beforeIds = new Set(
    (JSON.parse(await control.listSessions()) as { id: string }[]).map((item) => item.id),
  );
  expect(beforeIds.size).toBe(0);

  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  expect(app.texts()).toContain("No threads yet");
  await app.press("id:new-session");
  await app.waitUntil(() => app.texts().includes("What are we building?"), { timeout: 10000 });

  // Starting a new thread must not create an empty session on disk.
  const draftIds = new Set(
    (JSON.parse(await control.listSessions()) as { id: string }[]).map((item) => item.id),
  );
  expect(draftIds).toEqual(beforeIds);
});

test("a draft thread picks model and effort in the composer and remembers them", async () => {
  const control = new Daemon();
  await control.connect();
  const catalog = JSON.parse(await control.listModels()) as Array<{
    id: string;
    display_name?: string | null;
    provider?: string | null;
    reasoning_efforts?: string[] | null;
  }>;
  expect(catalog.length).toBeGreaterThan(0);
  const target = catalog[0]!;
  const targetLabel = target.display_name || target.id;
  const fallbackEfforts = ["low", "medium", "high", "xhigh", "max"];
  const effort =
    target.reasoning_efforts && target.reasoning_efforts.length > 0
      ? target.reasoning_efforts[0]!
      : fallbackEfforts[0]!;
  for (const item of JSON.parse(await control.listSessions()) as { id: string }[]) {
    await control.request(
      JSON.stringify({ method: "remove_session", session_id: item.id }),
    );
  }

  const app = await open("./App.tsx", { width: 1440, height: 900, platform: "linux" });
  await app.waitUntil(() => app.texts().includes("Connected"), { timeout: 20000 });
  await app.press("id:new-session");
  await app.waitUntil(() => app.texts().includes("What are we building?"), { timeout: 10000 });

  // Model and effort live in the composer footer, not in the conversation header.
  expect(app.shows("id:model-switcher")).toBe(false);
  const effortFrame = app.layout("id:effort-trigger");
  const footerFrame = app.layout("id:composer-footer");
  expect(effortFrame !== null).toBe(true);
  expect(footerFrame !== null).toBe(true);
  expect(effortFrame!.y).toBeGreaterThanOrEqual(footerFrame!.y);

  await app.press("id:composer-model-trigger");
  const optionId = `id:composer-model-menu-opt-${target.id}`;
  await app.waitFor(optionId, { timeout: 3000 });
  if (target.provider) {
    expect(app.accessibility(optionId)!.name).toContain(target.provider);
  }
  await app.press(optionId);
  await app.waitUntil(
    () => app.texts("id:composer-model-trigger").includes(targetLabel),
    { timeout: 3000 },
  );

  await app.press("id:effort-trigger");
  await app.waitFor(`id:effort-menu-${effort}`, { timeout: 3000 });
  await app.press(`id:effort-menu-${effort}`);
  await app.waitUntil(
    () => app.texts("id:effort-trigger").some((text) => text.includes(effort)),
    { timeout: 3000 },
  );

  // The picks are remembered: a fresh draft starts from the same model and effort
  // without creating a session on disk.
  const beforeDraft = new Set(
    (JSON.parse(await control.listSessions()) as { id: string }[]).map((item) => item.id),
  );
  await app.press("id:new-session");
  await app.waitUntil(() => app.texts().includes("What are we building?"), { timeout: 10000 });
  const afterDraft = new Set(
    (JSON.parse(await control.listSessions()) as { id: string }[]).map((item) => item.id),
  );
  expect([...afterDraft].sort()).toEqual([...beforeDraft].sort());
  await app.waitUntil(
    () => app.texts("id:composer-model-trigger").includes(targetLabel),
    { timeout: 3000 },
  );
  await app.waitUntil(
    () => app.texts("id:effort-trigger").some((text) => text.includes(effort)),
    { timeout: 3000 },
  );
});

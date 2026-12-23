import { t } from "nsh/i18n";
import type { AppModel } from "./app-model";
import { parseJson } from "./workspace-state";
import type { ProjectScriptRow } from "./workspace-types";

let terminalSequence = 1_000_000_000;

export function runWorktreeSetup(
  model: AppModel,
  sourceCwd: string,
  worktreePath: string,
): boolean {
  if (!sourceCwd || !worktreePath || !model.client.getProjectScripts) {
    return false;
  }
  const parsed = parseJson<{ ok?: boolean; items?: ProjectScriptRow[]; error?: string }>(
    model.client.getProjectScripts(sourceCwd),
    { ok: false },
  );
  if (!parsed.ok) {
    model.toast(parsed.error ?? t("header.scripts_read_failed"), undefined, "danger");
    return false;
  }
  const setup = (parsed.items ?? []).filter(
    (item) => item.setup && item.command.trim().length > 0,
  );
  if (setup.length === 0) {
    return false;
  }
  const snapshot = model.state();
  const active = snapshot.sessions.find((session) => session.id === snapshot.activeId);
  let sessionId: string | null = null;
  if (active && active.cwd === worktreePath) {
    sessionId = active.id;
  } else {
    const existing = snapshot.sessions.find(
      (session) => !session.archived && session.cwd === worktreePath,
    );
    sessionId = existing?.id ?? null;
  }
  if (!sessionId) {
    if (!model.client.createSession) {
      model.toast(t("header.open_conversation_for_script"), undefined, "danger");
      return false;
    }
    const created = parseJson<{ ok?: boolean; id?: string; error?: string }>(
      model.client.createSession(worktreePath),
      { ok: false },
    );
    if (!created.ok || !created.id) {
      model.toast(
        created.error ?? t("header.worktree_setup_failed"),
        undefined,
        "danger",
      );
      return false;
    }
    sessionId = created.id;
    model.refresh();
  }
  if (!model.client.select(sessionId) && model.activeId() !== sessionId) {
    model.toast(t("header.worktree_setup_failed"), undefined, "danger");
    return false;
  }
  model.refresh();
  const target = model.activeId() ?? sessionId;
  const first = setup[0];
  const followUps = setup.slice(1).map((item) => ({
    command: item.command,
    name: item.name || undefined,
  }));
  model.terminalOpen.set(true);
  model.terminalCommand.set({
    command: first.command,
    name: first.name || undefined,
    sessionId: target,
    followUps: followUps.length > 0 ? followUps : undefined,
    seq: ++terminalSequence,
  });
  return true;
}

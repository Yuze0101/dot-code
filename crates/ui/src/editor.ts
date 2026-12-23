import { Storage } from "nsh";
import type { AppModel } from "./app-model";
import { parseActionResult } from "./workspace-state";

export async function readEditorPreference(): Promise<string> {
  try {
    const raw = await Promise.resolve(Storage.getItem("dotcode.editor"));
    if (raw && raw.trim()) {
      return raw.trim();
    }
  } catch {
    return "code";
  }
  return "code";
}

export async function openInEditor(
  model: AppModel,
  path: string,
  line?: number | null,
): Promise<{ ok: boolean; error?: string }> {
  if (!model.client.fileAction) {
    return { ok: false };
  }
  const editor = await readEditorPreference();
  return parseActionResult(
    model.client.fileAction("work", path, "editor", editor, line ?? null),
  );
}

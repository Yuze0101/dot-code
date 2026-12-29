import { signal, Storage } from "nsh";

/** Picks made on a local draft thread (model + reasoning effort). They are
 * remembered across drafts so a new thread starts with the choices the user
 * last made instead of the daemon defaults. */
export interface DraftPicks {
  model: string | null;
  effort: string | null;
}

const DRAFT_PICKS_KEY = "dot-code.desktop.draftPicks";

export const draftPicks = signal<DraftPicks>({ model: null, effort: null });

let loadPromise: Promise<void> | null = null;

function parsePicks(raw: string | null): DraftPicks | null {
  if (!raw) return null;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return null;
    const record = parsed as Record<string, unknown>;
    return {
      model: typeof record.model === "string" ? record.model : null,
      effort: typeof record.effort === "string" ? record.effort : null,
    };
  } catch {
    // Broken storage entry: fall back to the daemon defaults.
    return null;
  }
}

/** Read the remembered draft picks once; later calls share the first read. */
export function loadDraftPicks(): Promise<void> {
  if (!loadPromise) {
    loadPromise = Storage.getItem(DRAFT_PICKS_KEY)
      .then((raw) => {
        const picks = parsePicks(raw);
        if (picks) draftPicks.set(picks);
      })
      .catch(() => {
        // Storage unavailable: keep the in-memory picks.
      });
  }
  return loadPromise;
}

function saveDraftPicks(picks: DraftPicks): void {
  draftPicks.set(picks);
  void Storage.setItem(DRAFT_PICKS_KEY, JSON.stringify(picks)).catch(() => {});
}

/** Remember a draft pick. Passing `null` clears it, so the composer "Default"
 * entries reset the remembered choice too. */
export function rememberDraftPick(patch: Partial<DraftPicks>): void {
  saveDraftPicks({ ...draftPicks(), ...patch });
}

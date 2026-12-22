import { signal, Storage } from "nsh";
import { parseJson } from "./workspace-state";

export const MODEL_FAVORITES_KEY = "dotcode.modelFavorites";

const favorites = signal<Record<string, string[]>>({});
const touchedScopes = new Set<string>();

function sanitize(raw: unknown): Record<string, string[]> {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return {};
  }
  const result: Record<string, string[]> = {};
  for (const [scope, ids] of Object.entries(raw as Record<string, unknown>)) {
    if (!Array.isArray(ids)) {
      continue;
    }
    const clean: string[] = [];
    for (const id of ids) {
      if (typeof id === "string" && id.length > 0 && !clean.includes(id)) {
        clean.push(id);
      }
    }
    result[scope] = clean;
  }
  return result;
}

Promise.resolve(Storage.getItem(MODEL_FAVORITES_KEY))
  .then((raw) => {
    if (!raw) {
      return;
    }
    const loaded = sanitize(parseJson<unknown>(raw, {}));
    favorites.update((current) => {
      if (touchedScopes.size === 0) {
        return loaded;
      }
      const merged = { ...loaded };
      for (const scope of touchedScopes) {
        merged[scope] = current[scope] ?? [];
      }
      return merged;
    });
  })
  .catch(() => {});

function persist(map: Record<string, string[]>) {
  Promise.resolve(Storage.setItem(MODEL_FAVORITES_KEY, JSON.stringify(map))).catch(() => {});
}

export function modelFavorites(scope: string): string[] {
  return favorites()[scope] ?? [];
}

export function hasStoredModelFavorites(scope: string): boolean {
  return Object.prototype.hasOwnProperty.call(favorites(), scope);
}

export function writeModelFavorites(scope: string, ids: string[]) {
  const current = favorites();
  const clean: string[] = [];
  for (const id of ids) {
    if (id.length > 0 && !clean.includes(id)) {
      clean.push(id);
    }
  }
  touchedScopes.add(scope);
  const map = { ...current, [scope]: clean };
  favorites.set(map);
  persist(map);
}

export function setModelFavorite(scope: string, modelId: string, favorite: boolean) {
  const ids = modelFavorites(scope);
  const next = favorite
    ? ids.includes(modelId)
      ? ids
      : [...ids, modelId]
    : ids.filter((id) => id !== modelId);
  if (next === ids) {
    return;
  }
  writeModelFavorites(scope, next);
}

export function toggleModelFavorite(scope: string, modelId: string) {
  setModelFavorite(scope, modelId, !modelFavorites(scope).includes(modelId));
}

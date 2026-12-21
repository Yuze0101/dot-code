import { signal, Storage } from "nsh";

const SEEN_KEY = "dotcode.seen";

export const MANUAL_UNREAD = -1;

export interface SeenSession {
  id: string;
  updatedAt: string;
  running?: boolean;
  status?: string;
  busy?: boolean;
  seen?: number;
}

const seen = signal<Record<string, number>>({});

Promise.resolve(Storage.getItem(SEEN_KEY))
  .then((raw) => {
    if (!raw) {
      return;
    }
    const parsed = JSON.parse(raw) as Record<string, number>;
    if (!parsed || typeof parsed !== "object") {
      return;
    }
    seen.update((current) => ({ ...parsed, ...current }));
  })
  .catch(() => {});

function persist() {
  const value = seen();
  Promise.resolve(Storage.setItem(SEEN_KEY, JSON.stringify(value))).catch(() => {});
}

export function seenState(): Record<string, number> {
  return seen();
}

export function seenValue(id: string): number | undefined {
  return seen()[id];
}

export function markSeen(id: string, at?: number) {
  if (!id) {
    return;
  }
  const stamp = at ?? Date.now() / 1000;
  seen.update((current) => {
    const previous = current[id] ?? 0;
    const next = Math.max(previous, stamp);
    if (id in current && next === previous) {
      return current;
    }
    return { ...current, [id]: next };
  });
  persist();
}

export function unmarkSeen(id: string, at?: number) {
  if (!id) {
    return;
  }
  seen.update((current) => ({ ...current, [id]: at ?? 0 }));
  persist();
}

export function markManualUnread(id: string) {
  unmarkSeen(id, MANUAL_UNREAD);
}

export function updatedSeconds(value: string | number | null | undefined): number {
  if (typeof value === "number") {
    if (!Number.isFinite(value) || value <= 0) {
      return 0;
    }
    return value > 1e12 ? value / 1000 : value;
  }
  if (!value || typeof value !== "string" || value === "now") {
    return 0;
  }
  const ms = Date.parse(value);
  return Number.isFinite(ms) ? ms / 1000 : 0;
}

export function isRunningSession(session: {
  running?: boolean;
  status?: string;
  busy?: boolean;
}): boolean {
  return (
    session.running === true ||
    session.status === "running" ||
    session.status === "waiting" ||
    session.busy === true
  );
}

export function isSessionUnread(session: SeenSession): boolean {
  if (isRunningSession(session)) {
    return false;
  }
  const local = seen()[session.id];
  if (local === MANUAL_UNREAD) {
    return true;
  }
  const reviewed =
    local !== undefined
      ? local
      : typeof session.seen === "number"
        ? session.seen
        : 0;
  return updatedSeconds(session.updatedAt) > reviewed + 1;
}

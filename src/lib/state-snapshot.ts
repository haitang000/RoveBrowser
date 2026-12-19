import { toRaw } from "vue";

type Row = { id: string; url?: string };
type OnNavigation = (id: string) => void;
interface ListPatch { upsert: Row[]; order?: string[] }

export interface StatePatch {
  type: "statePatch";
  fields: Record<string, unknown>;
  removed: string[];
  lists: Record<string, ListPatch>;
}

// Transport and UI keep separate arrays. Most patches replace one row in
// place, so neither needs a full ID index or a reconstructed order.
function patchRows(before: Row[], { upsert, order }: ListPatch, reuse: boolean, onNavigation?: OnNavigation): Row[] {
  if (!order && upsert.length <= 1) {
    const row = upsert[0];
    if (!row) return before;
    const index = before.findIndex(item => item.id === row.id);
    if (index < 0) return before;
    const value = reuse ? shareSnapshot(before[index], row) : row;
    if (value === before[index]) return before;
    if (onNavigation && before[index].url !== row.url) onNavigation(row.id);
    const next = before.slice();
    next[index] = value;
    return next;
  }
  if (!order) {
    // Index only the replacements. Native rows have unique IDs, so scanning
    // can stop once all requested rows have been found.
    const pending = new Map<string, Row>();
    for (const row of upsert) pending.set(row.id, row);
    let next = before;
    for (let i = 0; i < before.length && pending.size; i++) {
      const old = before[i];
      const row = pending.get(old.id);
      if (!row) continue;
      pending.delete(row.id);
      const value = reuse ? shareSnapshot(old, row) : row;
      if (value === old) continue;
      if (onNavigation && old.url !== row.url) onNavigation(row.id);
      if (next === before) next = before.slice();
      next[i] = value;
    }
    return next;
  }
  const byId = new Map<string, Row>();
  for (const row of before) byId.set(row.id, row);
  for (const row of upsert) byId.set(row.id, reuse ? shareSnapshot(byId.get(row.id), row) : row);
  const next = order.map(id => byId.get(id)!);
  return next.length === before.length && next.every((row, index) => row === before[index]) ? before : next;
}

export function expandSnapshot<T extends object>(current: T, patch: StatePatch): T {
  const next = { ...current, ...patch.fields } as Record<string, unknown>;
  for (const key of patch.removed) delete next[key];
  for (const [key, changes] of Object.entries(patch.lists)) {
    next[key] = patchRows(next[key] as Row[], changes, false);
  }
  return next as T;
}

// A native patch already names every changed branch. Only compare its upserts;
// walking the reconstructed snapshot would revisit all cached icons and rows.
export function applySnapshotPatch<T extends object>(current: T, patch: StatePatch, onNavigation?: OnNavigation): void {
  const target = current as Record<string, unknown>;
  const raw = toRaw(target);
  for (const key of patch.removed) delete target[key];
  for (const [key, value] of Object.entries(patch.fields)) target[key] = shareSnapshot(raw[key], value);
  for (const [key, changes] of Object.entries(patch.lists)) {
    const before = raw[key] as Row[];
    const next = patchRows(before, changes, true,
      key === "tabs" || key === "pins" || key === "favorites" ? onNavigation : undefined);
    if (next !== before) target[key] = next;
  }
}

// Native snapshots contain JSON values. Reuse unchanged branches so receiving
// a tab title does not invalidate every space, setting and saved-page component.
export function shareSnapshot<T>(previous: T | undefined, incoming: T): T;
export function shareSnapshot(previous: unknown, incoming: unknown): unknown {
  previous = toRaw(previous);
  if (previous === incoming) return previous;
  if (!previous || !incoming || typeof previous !== "object" || typeof incoming !== "object") return incoming;
  if (Array.isArray(previous) && Array.isArray(incoming)) {
    let byId: Map<unknown, unknown> | undefined;
    let next = previous;
    for (let i = 0; i < incoming.length; i++) {
      const value = incoming[i];
      let old = previous[i];
      // Most snapshots keep their order. Only index on the first displaced ID.
      if (value && typeof value === "object" && "id" in value && value.id !== old?.id) {
        if (!byId) {
          byId = new Map();
          for (const item of previous) {
            if (item && typeof item === "object" && "id" in item) byId.set(item.id, item);
          }
        }
        old = byId.get(value.id);
      }
      const shared = shareSnapshot(old, value);
      if (shared === previous[i] && i < previous.length) continue;
      if (next === previous) next = previous.slice(0, incoming.length);
      next[i] = shared;
    }
    return next.length === incoming.length ? next : next.slice(0, incoming.length);
  }
  if (Array.isArray(previous) || Array.isArray(incoming)) return incoming;
  const old = previous as Record<string, unknown>;
  const next: Record<string, unknown> = { ...incoming };
  const keys = Object.keys(next);
  let equal = Object.keys(old).length === keys.length;
  for (const key of keys) {
    const shared = shareSnapshot(old[key], next[key]);
    if (shared !== next[key]) next[key] = shared;
    if (shared !== old[key] || !Object.hasOwn(old, key)) equal = false;
  }
  return equal ? previous : next;
}

export function applySnapshot<T extends object>(current: T, incoming: T): void {
  const next = shareSnapshot(current, incoming);
  // Keep the reactive root too: effects reading activeTab should not invalidate
  // consumers that only read spaces or settings.
  for (const key of Object.keys(current) as (keyof T)[]) if (!Object.hasOwn(next, key)) delete current[key];
  Object.assign(current, next);
}

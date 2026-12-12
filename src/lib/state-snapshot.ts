import { toRaw } from "vue";

type Row = { id: string };
interface ListPatch { upsert: Row[]; order?: string[] }

export interface StatePatch {
  type: "statePatch";
  fields: Record<string, unknown>;
  removed: string[];
  lists: Record<string, ListPatch>;
}

// Transport and UI keep separate arrays. Most patches replace one row in
// place, so neither needs a full ID index or a reconstructed order.
function patchRows(before: Row[], { upsert, order }: ListPatch, reuse: boolean): Row[] {
  if (!order && upsert.length <= 1) {
    const row = upsert[0];
    if (!row) return before;
    const index = before.findIndex(item => item.id === row.id);
    if (index < 0) return before;
    const value = reuse ? shareSnapshot(before[index], row) : row;
    if (value === before[index]) return before;
    const next = before.slice();
    next[index] = value;
    return next;
  }
  const byId = new Map<string, Row>();
  for (const row of before) byId.set(row.id, row);
  for (const row of upsert) byId.set(row.id, reuse ? shareSnapshot(byId.get(row.id), row) : row);
  const next = order ? order.map(id => byId.get(id)!) : before.map(row => byId.get(row.id)!);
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
export function applySnapshotPatch<T extends object>(current: T, patch: StatePatch): void {
  const target = current as Record<string, unknown>;
  const raw = toRaw(target);
  for (const key of patch.removed) delete target[key];
  for (const [key, value] of Object.entries(patch.fields)) target[key] = shareSnapshot(raw[key], value);
  for (const [key, changes] of Object.entries(patch.lists)) {
    const before = raw[key] as Row[];
    const next = patchRows(before, changes, true);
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
    const byId = new Map(previous.flatMap(value => value && typeof value === "object" && "id" in value ? [[value.id, value]] : []));
    const next = incoming.map((value, index) => shareSnapshot(
      value && typeof value === "object" && "id" in value ? byId.get(value.id) : previous[index], value,
    ));
    return next.length === previous.length && next.every((value, index) => value === previous[index]) ? previous : next;
  }
  if (Array.isArray(previous) || Array.isArray(incoming)) return incoming;
  const old = previous as Record<string, unknown>;
  const next = Object.fromEntries(Object.entries(incoming).map(([key, value]) => [key, shareSnapshot(old[key], value)]));
  return Object.keys(old).length === Object.keys(next).length && Object.keys(next).every(key => Object.hasOwn(old, key) && old[key] === next[key]) ? previous : next;
}

export function applySnapshot<T extends object>(current: T, incoming: T): void {
  const next = shareSnapshot(current, incoming);
  // Keep the reactive root too: effects reading activeTab should not invalidate
  // consumers that only read spaces or settings.
  for (const key of Object.keys(current) as (keyof T)[]) if (!Object.hasOwn(next, key)) delete current[key];
  Object.assign(current, next);
}

import { computed, effect, reactive } from "vue";
import { expect, it } from "vitest";
import { applySnapshot, applySnapshotPatch, expandSnapshot } from "../src/lib/state-snapshot";

it("reports only navigated thumbnail sources without reading untouched URLs", () => {
  const state = {
    tabs: [{ id: "a", url: "same" }, { id: "b", url: "old" }, { id: "c", get url(): string { throw Error("untouched"); } }],
    pins: [{ id: "p", url: "old" }], favorites: [{ id: "f", url: "old" }],
    spaces: [{ id: "space", url: "old" }],
  };
  const changed: string[] = [];
  const update = (id: string) => ({ id, url: "new" });
  applySnapshotPatch(state, { type: "statePatch", fields: {}, removed: [], lists: {
    tabs: { upsert: [{ id: "a", url: "same" }, update("b")] },
    pins: { upsert: [update("p")] }, favorites: { upsert: [update("f")] },
    spaces: { upsert: [update("space")] },
  } }, id => changed.push(id));
  expect(changed).toEqual(["b", "p", "f"]);
});

it("a tab change updates its consumers without rerunning unrelated effects", () => {
  const state = reactive({ activeTab: "a", tabs: [{ id: "a", title: "First" }, { id: "b", title: "Second" }], settings: { reduceMotion: false }, spaces: [{ id: "home", name: "Home" }] });
  const first = state.tabs[0], second = state.tabs[1], spaces = state.spaces, settings = state.settings;
  let settingRuns = 0, spaceRuns = 0, title = "";
  effect(() => { settingRuns++; void state.settings.reduceMotion; });
  effect(() => { spaceRuns++; void state.spaces[0].name; });
  const active = computed(() => state.tabs.find(tab => tab.id === state.activeTab));
  effect(() => { title = active.value!.title; });
  applySnapshot(state, { ...JSON.parse(JSON.stringify(state)), activeTab: "b" });
  expect(title).toBe("Second");
  expect(state.tabs[0]).toBe(first);
  expect(state.tabs[1]).toBe(second);
  expect(state.spaces).toBe(spaces);
  expect(state.settings).toBe(settings);
  expect([settingRuns, spaceRuns]).toEqual([1, 1]);
  const incoming = JSON.parse(JSON.stringify(state));
  incoming.tabs[1].title = "Updated";
  applySnapshot(state, incoming);
  expect(title).toBe("Updated");
  expect(state.tabs[0]).toBe(first);
  expect([settingRuns, spaceRuns]).toEqual([1, 1]);
});

it("reordering, removal and nested preference changes retain the correct identity", () => {
  const state = reactive<{ tabs: { id: string; icon?: string }[]; newTab: { widgets: { id: string; text?: string }[] }; optional?: string }>({ tabs: [{ id: "a", icon: "old" }, { id: "b" }], newTab: { widgets: [{ id: "notes", text: "old" }] }, optional: "remove" });
  const second = state.tabs[1];
  applySnapshot(state, { tabs: [{ id: "b" }, { id: "a" }], newTab: { widgets: [{ id: "notes", text: "new" }] } });
  expect(state.tabs[0]).toBe(second);
  expect(state.tabs[1]).toEqual({ id: "a" });
  expect(state).not.toHaveProperty("optional");
  expect(state.newTab.widgets[0].text).toBe("new");
  applySnapshot(state, { tabs: [], newTab: { widgets: [] } });
  expect(state.tabs).toEqual([]);
  expect(state.newTab.widgets).toEqual([]);
});

it("native patches preserve unchanged rows, replace complete rows, and remove stale fields", () => {
  const before = { activeTab: "a", sidebarWidth: 300, tabs: [{ id: "a", title: "A", favicon: "old" }, { id: "b", title: "B" }], pins: [{ id: "saved" }] };
  const next = expandSnapshot(before, { type: "statePatch", fields: { activeTab: "b" }, removed: ["sidebarWidth"], lists: { tabs: { upsert: [{ id: "a", title: "Changed" } as { id: string }] } } });
  expect(next.tabs).toEqual([{ id: "a", title: "Changed" }, { id: "b", title: "B" }]);
  expect(next.tabs[1]).toBe(before.tabs[1]);
  expect(next.pins).toBe(before.pins);
  expect(next).not.toHaveProperty("sidebarWidth");
  expect(before.tabs[0].favicon).toBe("old");
  const reordered = expandSnapshot(next, { type: "statePatch", fields: {}, removed: [], lists: { tabs: { upsert: [{ id: "new" }], order: ["new", "b"] }, pins: { upsert: [], order: [] } } });
  expect(reordered.tabs.map(row => row.id)).toEqual(["new", "b"]);
  expect(reordered.tabs[1]).toBe(before.tabs[1]);
  expect(reordered.pins).toEqual([]);
});

it("applies patches without reading unchanged row payloads or invalidating unrelated consumers", () => {
  let payloadReads = 0;
  const state = reactive({
    activeTab: "a", optional: true,
    tabs: [{ id: "a", title: "A", favicon: "old" }, { id: "b", get title() { payloadReads++; return "B"; } }],
    settings: { reduceMotion: false },
  });
  const second = state.tabs[1];
  let settingRuns = 0;
  effect(() => { settingRuns++; void state.settings.reduceMotion; });
  applySnapshotPatch(state, { type: "statePatch", fields: { activeTab: "b" }, removed: ["optional"], lists: { tabs: { upsert: [{ id: "a", title: "Changed" } as { id: string }] } } });
  expect(state.activeTab).toBe("b");
  expect(state).not.toHaveProperty("optional");
  expect(state.tabs[0]).toEqual({ id: "a", title: "Changed" });
  expect(state.tabs[1]).toBe(second);
  expect(payloadReads).toBe(0);
  expect(settingRuns).toBe(1);
});

it("reuses equal upserts and keeps patch ordering, insertion and removal authoritative", () => {
  const state = reactive({ tabs: [{ id: "a", title: "A" }, { id: "b", title: "B" }], settings: { reduceMotion: false } });
  const tabs = state.tabs, first = state.tabs[0], second = state.tabs[1], settings = state.settings;
  applySnapshotPatch(state, { type: "statePatch", fields: { settings: { reduceMotion: false } }, removed: [], lists: { tabs: { upsert: [{ id: "a", title: "A" } as { id: string }] } } });
  expect(state.tabs).toBe(tabs);
  expect(state.settings).toBe(settings);
  applySnapshotPatch(state, { type: "statePatch", fields: {}, removed: [], lists: { tabs: { upsert: [{ id: "c", title: "C" } as { id: string }], order: ["b", "c", "a"] } } });
  expect(state.tabs[0]).toBe(second);
  expect(state.tabs[2]).toBe(first);
  expect(state.tabs[1]).toEqual({ id: "c", title: "C" });
  applySnapshotPatch(state, { type: "statePatch", fields: {}, removed: [], lists: { tabs: { upsert: [], order: ["c"] } } });
  expect(state.tabs).toEqual([{ id: "c", title: "C" }]);
  applySnapshotPatch(state, { type: "statePatch", fields: {}, removed: [], lists: { tabs: { upsert: [], order: [] } } });
  expect(state.tabs).toEqual([]);
});

it("a single replacement stops looking up IDs at the matching row in both snapshots", () => {
  let reads = 0;
  const before = { tabs: [{ id: "a", title: "old" }, { get id() { reads++; return "b"; }, title: "B" }] };
  const state = reactive({ ...before });
  const replacement = { id: "a", title: "new" };
  const patch = { type: "statePatch" as const, fields: {}, removed: [], lists: { tabs: { upsert: [replacement] } } };
  const transport = expandSnapshot(before, patch);
  applySnapshotPatch(state, patch);
  expect(reads).toBe(0);
  expect(before.tabs[0].title).toBe("old");
  expect(transport.tabs[0]).toBe(replacement);
  expect(state.tabs[0].title).toBe("new");
  expect(transport.tabs[1]).toBe(before.tabs[1]);
});

it("multiple replacements preserve the original order and reuse equal UI rows", () => {
  const before = { tabs: [{ id: "a", title: "A" }, { id: "b", title: "B" }] };
  const state = reactive({ ...before });
  const first = state.tabs[0];
  const upsert = [{ id: "b", title: "new" }, { ...before.tabs[0] }];
  const patch = { type: "statePatch" as const, fields: {}, removed: [], lists: { tabs: { upsert } } };
  const transport = expandSnapshot(before, patch);
  applySnapshotPatch(state, patch);
  expect(transport.tabs).toEqual([upsert[1], upsert[0]]);
  expect(state.tabs).toEqual(transport.tabs);
  expect(state.tabs[0]).toBe(first);
});

it("stops scanning after the last replacement and skips unchanged batches", () => {
  let reads = 0;
  const before = { tabs: [{ id: "a" }, { id: "b" }, { get id() { reads++; return "c"; } }] };
  const state = reactive({ ...before });
  const tabs = state.tabs;
  const patch = { type: "statePatch" as const, fields: {}, removed: [], lists: { tabs: { upsert: [{ id: "b" }, { id: "a" }] } } };
  const transport = expandSnapshot(before, patch);
  applySnapshotPatch(state, patch);
  expect(reads).toBe(0);
  expect(state.tabs).toBe(tabs);
  expect(transport.tabs[0]).toBe(patch.lists.tabs.upsert[1]);
  expect(transport.tabs[2]).toBe(before.tabs[2]);
});

it("shares matching prefixes, moved rows and nested arrays across full snapshots", () => {
  const state = reactive({ tabs: ["a", "b", "c"].map(id => ({ id, tags: ["old"] })) });
  const [a, b, c] = state.tabs;
  applySnapshot(state, { tabs: ["a", "c", "b", "d"].map(id => ({ id, tags: ["old"] })) });
  expect(state.tabs[0]).toBe(a);
  expect(state.tabs[1]).toBe(c);
  expect(state.tabs[2]).toBe(b);
  expect(state.tabs[3].id).toBe("d");
  applySnapshot(state, { tabs: [{ id: "a", tags: ["old"] }, { id: "c", tags: [] }] });
  expect(state.tabs).toHaveLength(2);
  expect(state.tabs[0]).toBe(a);
  expect(state.tabs[1].tags).toEqual([]);
  expect(c.tags).toEqual(["old"]);
});

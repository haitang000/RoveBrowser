import { computed, ref } from "vue";
import { expect, it } from "vitest";
import { sidebarTabRows } from "../src/lib/tab-rows";
import type { Tab } from "../src/lib/types";

it("reuses unsplit rows on selection changes and prioritizes active split links", () => {
  const active = ref("a");
  const tabs = ref<Tab[]>(["a", "b", "c"].map(id => ({
    id, spaceId: "home", title: id, url: "https://example.org", pinned: false,
  })));
  const rows = computed(() => sidebarTabRows([], tabs.value, [], () => active.value).tabs);
  const initial = rows.value;
  active.value = "b";
  expect(rows.value).toBe(initial);

  tabs.value[0].splitWith = "c";
  tabs.value[1].splitWith = "c";
  expect(rows.value.find(row => row.panes)?.panes?.map(tab => tab.id)).toEqual(["b", "c"]);
  active.value = "a";
  expect(rows.value.find(row => row.panes)?.panes?.map(tab => tab.id)).toEqual(["a", "c"]);
});

it("retains the unaffected sidebar section and clears stale split panes", () => {
  const make = (id: string): Tab => ({ id, spaceId: "home", title: id, url: "https://example.org", pinned: false });
  const pins = [{ ...make("p"), pinned: true }];
  const tabs = [make("a"), make("b")];
  const active = () => "a";
  const initial = sidebarTabRows(pins, tabs, [], active);
  expect(sidebarTabRows([...pins], [...tabs], [make("favorite")], active, undefined, initial)).toBe(initial);
  const updated = sidebarTabRows(pins, [tabs[0], { ...tabs[1], title: "New" }], [], active, undefined, initial);
  expect(updated.pins).toBe(initial.pins);
  expect(updated.tabs[0]).toBe(initial.tabs[0]);
  expect(updated.tabs[1].tab.title).toBe("New");
  expect(initial.tabs[1].tab.title).toBe("b");
  const split = sidebarTabRows(pins, [{ ...tabs[0], splitWith: "p" }, tabs[1]], [], active, undefined, updated);
  expect(split.pins[0].panes).toHaveLength(2);
  const restored = sidebarTabRows(pins, tabs, [], active, undefined, split);
  expect(restored.pins[0].panes).toBeUndefined();
  expect(restored.tabs).toEqual(initial.tabs);
});

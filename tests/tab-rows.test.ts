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

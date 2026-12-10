import { expect, test } from "vitest";
import { initialState, reduce } from "../src/lib/preview";
import { awakeSiteKey, normalizeAwakeSites } from "../src/lib/tab-sleep";

test("sleep exceptions use exact normalized HTTP(S) hosts and leave global sleep alone", () => {
  let state = initialState();
  expect(state.awakeSites).toBeUndefined();
  state = reduce(state, { type: "siteKeepAwake", url: "https://WWW.Example.com.:8080/edit", enabled: true });
  state = reduce(state, { type: "siteKeepAwake", url: "http://www.example.com/other", enabled: true });
  expect(state.awakeSites).toEqual(["www.example.com"]);
  expect(state.awakeSites).not.toContain(awakeSiteKey("https://example.com"));
  expect(state.awakeSites).not.toContain(awakeSiteKey("https://sub.www.example.com"));
  expect(awakeSiteKey("file://www.example.com/")).toBeUndefined();
  expect(normalizeAwakeSites(["www.example.com", "www.example.com", "https://example.com", null])).toEqual(["www.example.com"]);
  state = reduce(state, { type: "siteKeepAwake", url: "https://www.example.com", enabled: false });
  expect(state.awakeSites).toEqual([]);
  expect(state.settings?.sleepTabs).toBe(true);
});

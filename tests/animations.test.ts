import { expect, test } from "vitest";
import { animationEnabled, animationGroups, animationIds, animationOverridesFor } from "../src/lib/animations";
import { english } from "../src/lib/locales/en";
import { traditionalChinese } from "../src/lib/locales/zh-TW";
import { settingsFor } from "../src/lib/settings";

test("animation IDs are unique and every group and toggle has a translation", () => {
  expect(new Set(animationIds).size).toBe(animationIds.length);
  for (const [group, items] of animationGroups) {
    for (const label of [group, ...items.map(([, title]) => title)]) {
      expect(english[label], label).toBeTruthy();
      expect(traditionalChinese[label], label).toBeTruthy();
    }
  }
});

test("old profiles retain preset defaults and individual choices stay independent", () => {
  const standard = settingsFor();
  const full = settingsFor({ sidebarResizeAnimation: "full" });
  expect(animationIds.filter(id => !animationEnabled(standard, id)).sort()).toEqual(["sidebarResize", "tabSwitch", "tabTilt"]);
  expect(animationIds.every(id => animationEnabled(full, id))).toBe(true);
  const overrides = { tabTilt: true, frame: false };
  for (const preset of [standard, full]) {
    const custom = settingsFor({ ...preset, animationOverrides: overrides, reduceMotion: true });
    for (const id of animationIds) {
      const expected = id === "tabTilt" || (id !== "frame" && animationEnabled(preset, id));
      expect(animationEnabled(custom, id), id).toBe(expected);
    }
  }
});

test("invalid stored animation choices fall back to the preset", () => {
  expect(animationOverridesFor(null)).toEqual({});
  expect(animationOverridesFor({ tabSwitch: "true", obsolete: true, tabTilt: false })).toEqual({ tabTilt: false });
});

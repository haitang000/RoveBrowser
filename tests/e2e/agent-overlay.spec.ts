import { expect, test } from "@playwright/test";
import { readFileSync } from "node:fs";

const overlay = readFileSync("native/src/agent-overlay.js", "utf8");

test("MCP cursor follows an eased arc without intercepting page input", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.setContent(`<style>button {position:fixed;inset:0;width:100%;height:100%}
    input {position:fixed;top:80%;left:80%}</style>
    <button onclick="this.textContent='clicked'">Page</button><input>`);
  // Capture the closed shadow root inside this isolated test fixture only.
  await page.evaluate(() => {
    const attach = Element.prototype.attachShadow;
    Element.prototype.attachShadow = function(init) {
      return (window as any).root = attach.call(this, init);
    };
  });
  const show = (action: string) => page.evaluate(`(${overlay})({
    scope:"test", activity:{agent:"ChatGPT", action:${JSON.stringify(action)}}, language:"zh-CN"
  })`);
  await show("Planning next step");
  await page.mouse.click(640, 42);
  await expect(page.locator("button")).toHaveText("clicked");
  await show("填写搜索框");
  const result = await page.evaluate(async () => {
    const { root, __roveActivity } = window as any;
    const input = document.querySelector("input")!;
    const motion = __roveActivity.move(input);
    const cursor = root.querySelector("main");
    const frames = cursor.getAnimations()[0].effect.getKeyframes();
    const [a, m, b] = [0, 12, 24].map(i => new DOMMatrix(frames[i].transform));
    await motion;
    const rect = input.getBoundingClientRect();
    return {
      bend: Math.hypot(m.m41 - (a.m41 + b.m41)/2, m.m42 - (a.m42 + b.m42)/2),
      target: [rect.x + rect.width / 2, rect.y + rect.height / 2],
      end: [b.m41, b.m42],
      labels: root.querySelector("section").textContent,
      hit: document.elementFromPoint(b.m41, b.m42) === input,
      hosts: document.querySelectorAll("html > div").length,
    };
  });
  expect(result.hosts).toBe(1);
  expect(result.bend).toBeGreaterThan(10);
  expect(result.end).toEqual(result.target);
  expect(result.labels).toBe("ChatGPT填写搜索框");
  expect(result.hit).toBe(true);
  await page.mouse.click(result.end[0], result.end[1]);
  await page.keyboard.type("user input");
  await expect(page.locator("input")).toHaveValue("user input");
  await page.emulateMedia({ reducedMotion: "reduce" });
  const reduced = await page.evaluate(async () => {
    const { root, __roveActivity } = window as any;
    await __roveActivity.move(document.querySelector("button"));
    const cursor = root.querySelector("main");
    const rect = cursor.getBoundingClientRect();
    return [cursor.getAnimations().length, rect.x, rect.y];
  });
  expect(reduced).toEqual([0, 640, 410]);
  await page.evaluate(() => (window as any).__roveActivity.close("test"));
  await expect(page.locator("html > div")).toHaveCount(0);
});

import { expect, test } from "@playwright/test";
import type { BrowserState } from "../../src/lib/types";

test("navigation icons move only on activation and respect reduced motion", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/");
  for (const [selector, direction] of [
    [".navigation-back", -1], [".navigation-forward", 1], [".navigation-reload-icons", 0],
  ] as const) {
    const button = page.locator(".browser-navigation button").filter({ has: page.locator(selector) });
    await button.hover();
    await expect(button).toHaveCSS("border-radius", "6px");
    await expect(button.locator("svg").first()).toHaveCSS("transform", "none");
    await expect(button).toHaveCSS("transition-duration", "0s");
    const motion = await button.evaluate((el: HTMLButtonElement) => {
      const icon = el.firstElementChild!;
      el.click();
      el.click();
      const animations = icon.getAnimations();
      const animation = animations[0]!;
      animation.pause();
      animation.currentTime = 55;
      const matrix = new DOMMatrix(getComputedStyle(icon).transform);
      animation.finish();
      return { count: animations.length, direction: Math.sign(matrix.e), scale: matrix.a };
    });
    expect(motion.count).toBe(1);
    expect(motion.direction).toBe(direction);
    expect(motion.scale).toBeLessThan(1);
    await expect(button.locator(selector)).toHaveCSS("transform", "none");
  }
  await page.emulateMedia({ reducedMotion: "reduce" });
  const back = page.locator(".navigation-back");
  await back.click();
  expect(await back.evaluate(el => el.getAnimations().length)).toBe(0);
});

test("the toolbar refresh arc and loading spinner share the button center", async ({ page }) => {
  // Load preview dependencies through Vite so its raw text imports are resolved.
  await page.goto("/");
  const initial: BrowserState = await page.evaluate(async (path) =>
    (await import(path)).initialState(), "/src/lib/preview.ts");
  await page.addInitScript((state) => {
    window.__ERA_NATIVE__ = true;
    window.__ERA_INITIAL_STATE__ = state;
    window.ipc = { postMessage(message) {
      if (JSON.parse(message).type !== "reload") return;
      const loading = structuredClone(state);
      loading.tabs.find((tab) => tab.id === loading.activeTab)!.loading = true;
      window.__ERA_RECEIVE__?.({ type: "state", state: loading });
    } };
  }, initial);
  await page.reload();

  const reload = page.locator(".browser-navigation button").filter({ has: page.locator(".navigation-reload-icons") });
  const spinner = reload.locator(".navigation-reload");
  const arrow = spinner.locator("path");
  const expectCenteredArc = async (icon: typeof spinner) => {
    const radii = await icon.locator("circle").evaluate((path: SVGGeometryElement) =>
      [0, 0.15, 0.3, 0.45, 0.6].map((fraction) => {
        const point = path.getPointAtLength(path.getTotalLength() * fraction);
        return Math.hypot(point.x - 8, point.y - 8);
      }),
    );
    for (const radius of radii) expect(radius).toBeCloseTo(5, 1);
  };

  await expect(arrow).toHaveCSS("opacity", "1");
  await expectCenteredArc(spinner);
  await reload.click();
  await expect(reload).toHaveAttribute("aria-busy", "true");
  await expect(arrow).toHaveCSS("opacity", "0");
  const arc = spinner.locator("circle");
  const lengths = await arc.evaluate(circle => {
    const animations = circle.getAnimations();
    animations.forEach(animation => animation.pause());
    return [720, 1080, 1440].map(ms => {
      animations.forEach(animation => animation.currentTime = ms);
      return parseFloat(getComputedStyle(circle).strokeDasharray);
    });
  });
  expect(lengths).toEqual([78, 12, 78]);

  const centers = await spinner.evaluate((svg: SVGSVGElement) => {
    const animation = svg.getAnimations()[0]!;
    animation.pause();
    const button = svg.closest("button")!.getBoundingClientRect();
    const center = { x: button.x + button.width / 2, y: button.y + button.height / 2 };
    return [0, 115, 230, 345].map((ms) => {
      animation.currentTime = ms;
      const matrix = svg.getScreenCTM()!;
      const point = new DOMPoint(8, 8).matrixTransform(matrix);
      return { x: point.x - center.x, y: point.y - center.y, sine: matrix.b };
    });
  });
  expect(Math.abs(centers[1]!.sine)).toBeGreaterThan(0.5); // Measure real rotation, not a static glyph.
  for (const center of centers) {
    expect(center.x).toBeCloseTo(0, 1);
    expect(center.y).toBeCloseTo(0, 1);
  }

  await arc.evaluate(el => { el.getAnimations().forEach(animation => animation.currentTime = 1080); });
  await page.evaluate(state => window.__ERA_RECEIVE__?.({ type: "state", state }), initial);
  await expect(reload).not.toHaveAttribute("aria-busy", "true");
  const growth = await arrow.evaluate(el => {
    const drawing = el.getAnimations().find(a => a instanceof CSSTransition && a.transitionProperty === "stroke-dashoffset")!;
    const delay = drawing.effect!.getTiming().delay!;
    drawing.pause();
    drawing.currentTime = delay + 45;
    const offset = parseFloat(getComputedStyle(el).strokeDashoffset);
    return offset;
  });
  expect(growth).toBeGreaterThan(0);
  expect(growth).toBeLessThan(1);
  // Interrupt the partially drawn arrow, then finish the second load.
  await reload.evaluate((el: HTMLButtonElement) => el.click());
  await expect(reload).toHaveAttribute("aria-busy", "true");
  await expect(arrow).toHaveCSS("opacity", "0");
  await expect(arrow).toHaveCSS("stroke-dashoffset", "1px");
  await page.evaluate(state => window.__ERA_RECEIVE__?.({ type: "state", state }), initial);
  await expect(arrow).toHaveCSS("opacity", "1");
  await expect(arrow).toHaveCSS("stroke-dashoffset", "0px");
  await expect(spinner).toHaveCSS("transform", "none");
  await expect(arc).toHaveCSS("stroke-dasharray", "85px, 15px");
});

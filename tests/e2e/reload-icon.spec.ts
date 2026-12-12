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
  const idle = reload.locator(".navigation-reload");
  const spinner = reload.locator(".reload-spinner");
  const expectCenteredArc = async (icon: typeof idle) => {
    const radii = await icon.locator("path").evaluate((path: SVGPathElement) =>
      [0, 0.15, 0.3, 0.45, 0.6].map((fraction) => {
        const point = path.getPointAtLength(path.getTotalLength() * fraction);
        return Math.hypot(point.x - 8, point.y - 8);
      }),
    );
    for (const radius of radii) expect(radius).toBeCloseTo(5, 1);
  };

  await expectCenteredArc(idle);
  await expectCenteredArc(spinner);
  await reload.click();
  await expect(reload).toHaveAttribute("aria-busy", "true");
  await expect(spinner).toHaveCSS("animation-play-state", "running");

  const centers = await spinner.evaluate((svg: SVGSVGElement) => {
    const animation = svg.getAnimations().find((item) => item instanceof CSSAnimation)!;
    animation.pause();
    const button = svg.closest("button")!.getBoundingClientRect();
    const center = { x: button.x + button.width / 2, y: button.y + button.height / 2 };
    return [0, 175, 350, 525].map((ms) => {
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
});

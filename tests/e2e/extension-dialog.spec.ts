import { expect, test, type Locator, type Page } from "@playwright/test";
import type { ExtensionsState } from "../../src/lib/extensions";

const steps = ["download", "verifySignature", "unpack", "readManifest"] as const;

async function showExtensionState(page: Page, state: Partial<ExtensionsState>) {
  await page.evaluate((extensions) => window.__ERA_RECEIVE__?.({
    type: "extensionsState",
    extensions: {
      items: null, review: null, preview: null, previewPending: false, completion: null, removal: null, popup: true, busy: false, progress: null, error: null,
      ...extensions,
    },
  }), state);
}

async function finishHeightTransition(frame: Locator) {
  await expect.poll(() => frame.evaluate(el => el.getAnimations().some(animation =>
    animation instanceof CSSTransition && animation.transitionProperty === "height"))).toBe(true);
  await frame.evaluate(el => el.getAnimations().forEach(animation => animation.finish()));
}

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => { window.__ERA_POPUP__ = true; });
});

test("extension stages report their own progress and the dialog resizes in both directions", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.addInitScript(() => {
    document.addEventListener("transitionrun", event => {
      const target = event.target;
      if (event.propertyName !== "height" || !(target instanceof HTMLElement)
        || !target.matches(".extension-dialog-viewport")) return;
      for (const animation of target.getAnimations()) animation.pause();
    });
  });
  await page.goto("/");
  await showExtensionState(page, {});
  const dialog = page.getByRole("dialog", { name: "确认安装扩展" });
  const frame = dialog.locator(".extension-dialog-viewport");
  const initial = (await dialog.boundingBox())!.height;

  await showExtensionState(page, { busy: true, progress: { steps: [...steps], current: "download", percent: 25 } });
  await expect(dialog.getByRole("progressbar")).toHaveCount(4);
  await expect(dialog.getByRole("progressbar", { name: "下载扩展" })).toHaveAttribute("aria-valuenow", "25");
  await expect(dialog.getByRole("progressbar", { name: "验证商店签名" })).toHaveAttribute("aria-valuetext", "等待中");
  await finishHeightTransition(frame);
  const expanded = (await dialog.boundingBox())!.height;
  expect(expanded).toBeGreaterThan(initial);

  await showExtensionState(page, { busy: true, progress: { steps: [...steps], current: "verifySignature", percent: null } });
  await expect(dialog.getByRole("progressbar", { name: "下载扩展" })).toHaveAttribute("aria-valuenow", "100");
  const verify = dialog.getByRole("progressbar", { name: "验证商店签名" });
  await expect(verify).toHaveAttribute("aria-valuetext", "进行中");
  await expect(verify).not.toHaveAttribute("aria-valuenow");

  await showExtensionState(page, { error: "无法准备商店扩展" });
  await expect(dialog.getByRole("alert")).toHaveText("无法准备商店扩展");
  await expect(dialog.getByRole("button", { name: "关闭" })).toBeFocused();
  await expect(dialog.getByRole("progressbar")).toHaveCount(0);
  await finishHeightTransition(frame);
  expect((await dialog.boundingBox())!.height).toBeLessThan(expanded);
});

test("extension identity is shown during preparation before a signed review is available", async ({ page }) => {
  await page.goto("/");
  const icon = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jR1sAAAAASUVORK5CYII=";
  await showExtensionState(page, { busy: true, previewPending: true });
  const dialog = page.getByRole("dialog", { name: "确认安装扩展" });
  await expect(dialog.getByRole("status")).toHaveText("正在读取扩展信息…");
  await expect(dialog.getByRole("progressbar")).toHaveCount(0);
  await showExtensionState(page, {
    busy: true,
    preview: { name: "Example Store Extension", icon },
    progress: { steps: [...steps], current: "download", percent: null },
  });
  await expect(dialog.getByRole("heading", { name: "Example Store Extension" })).toBeVisible();
  await expect(dialog.locator(".extension-icon img")).toHaveAttribute("src", icon);
  await expect(dialog.getByRole("progressbar", { name: "下载扩展" })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "安装扩展" })).toHaveCount(0);
  await expect(dialog.getByText(/已验证/)).toHaveCount(0);
  await showExtensionState(page, {
    review: { ticket: "review", name: "Verified manifest name", version: "1.0", source: "chromeStore", permissions: ["tabs"], hosts: [] },
  });
  await expect(dialog.getByRole("heading", { name: /Verified manifest name/ })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "安装扩展" })).toBeEnabled();
  await expect(dialog.getByText("Example Store Extension")).toHaveCount(0);
});

test("a successful install keeps the dialog open with the installed extension and a Done button", async ({ page }) => {
  await page.goto("/");
  const name = "Example Extension";
  await showExtensionState(page, {
    review: { ticket: "review", name, version: "1.0", source: "chromeStore", permissions: [], hosts: [] },
  });
  const confirm = page.getByRole("dialog", { name: "确认安装扩展" });
  await confirm.getByRole("button", { name: "安装扩展" }).click();
  await expect(confirm.getByRole("button", { name: "取消" })).toBeDisabled();

  await showExtensionState(page, { completion: { action: "install", item: { name } } });
  const finished = page.getByRole("dialog", { name: "扩展已安装" });
  await expect(finished.getByRole("heading", { name })).toBeVisible();
  await expect(finished.getByRole("status")).toHaveText("扩展已安装");
  await expect(finished.getByRole("progressbar")).toHaveCount(0);
  await expect(finished.getByRole("button", { name: "完成" })).toBeFocused();
  await expect(finished.getByRole("button")).toHaveCount(1);
  await showExtensionState(page, { popup: false });
  await expect(finished).toHaveCount(0);
});

test("successful removal keeps the dialog open without another uninstall button", async ({ page }) => {
  await page.goto("/");
  const name = "Example Extension";
  await showExtensionState(page, {
    removal: { ticket: "remove", item: { id: "fixture", name, version: "1.0", enabled: true, hasPage: false, source: "local" } },
  });
  const confirm = page.getByRole("dialog", { name: "确认卸载扩展" });
  await confirm.getByRole("button", { name: "确认卸载" }).click();
  await expect(confirm.getByRole("button", { name: "取消" })).toBeDisabled();

  await showExtensionState(page, { completion: { action: "remove", item: { name } } });
  const finished = page.getByRole("dialog", { name: "扩展已卸载" });
  await expect(finished.getByRole("heading", { name })).toBeVisible();
  await expect(finished.getByRole("status")).toHaveText("扩展已卸载");
  await expect(finished.getByRole("button", { name: "完成" })).toBeFocused();
  await expect(finished.getByRole("button")).toHaveCount(1);
});

test("reduced motion keeps a single indeterminate install bar visible without animation", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/");
  await showExtensionState(page, {});
  const dialog = page.getByRole("dialog", { name: "确认安装扩展" });
  const initial = (await dialog.boundingBox())!.height;

  await showExtensionState(page, { busy: true, progress: { steps: ["install"], current: "install", percent: null } });
  const bar = dialog.getByRole("progressbar");
  await expect(bar).toHaveCount(1);
  await expect(bar).toHaveAccessibleName("安装扩展");
  await expect(bar.locator(".extension-progress-fill")).toHaveCSS("animation-name", "none");
  await expect(dialog.locator(".extension-dialog-viewport")).toHaveCSS("transition-property", "none");
  await expect.poll(async () => (await dialog.boundingBox())!.height).toBeGreaterThan(initial);
});

import { expect, test } from "@playwright/test";

test("Space switcher buttons respond to pressing and respect reduced motion", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/");
  const trigger = page.locator(".browser-menu-trigger");
  await trigger.hover();
  await page.mouse.down();
  await expect(trigger).toHaveCSS("scale", "0.97");
  await page.mouse.up();
  await expect(trigger).toHaveCSS("scale", "none");

  const work = page.getByRole("menuitem", { name: "工作区 Work", exact: true });
  await work.hover();
  await work.evaluate((button) => {
    button.addEventListener("transitionrun", (event) => {
      if (event.propertyName === "scale") button.dataset.scaleTransition = "true";
    });
  });
  await page.mouse.down();
  await expect(work).toHaveAttribute("data-scale-transition", "true");
  await expect(work).toHaveCSS("scale", "0.97");
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect(work).toHaveCSS("scale", "none");
  await page.mouse.up();
  await expect(page.locator(".sidebar-header .space-name")).toHaveText("Work");
});

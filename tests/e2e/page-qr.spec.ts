import { expect, test } from "@playwright/test";

test("right-click a web tab and show its QR without a network connection", async ({ page, context }) => {
  await page.goto("/");
  const tab = page.getByRole("tab", { name: "GitHub", exact: true });
  await expect(tab).toBeVisible();
  await context.setOffline(true);
  await tab.click({ button: "right" });
  await page.getByRole("menuitem", { name: "生成网页二维码" }).click();
  const dialog = page.getByRole("dialog", { name: "网页二维码" });
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText("https://github.com/");
  await expect(dialog.locator("svg path")).toHaveAttribute("d", /^M4 4h1v1h-1z/);
  await expect(dialog.getByRole("button", { name: "关闭" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await page.getByRole("tab", { name: "New Tab", exact: true }).click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "生成网页二维码" })).toHaveCount(0);
});

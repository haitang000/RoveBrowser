import { expect, test } from "@playwright/test";

test("loads the QR code only on demand without public network access", async ({ page, context, baseURL }) => {
  const shellOrigin = new URL(baseURL!).origin;
  // The native shell reads these chunks from embedded assets. For HTTP-served
  // browser tests, allow the equivalent local shell requests, not public traffic.
  await context.route("**/*", (route) =>
    new URL(route.request().url()).origin === shellOrigin
      ? route.continue()
      : route.abort("internetdisconnected"),
  );
  const qrRequests: string[] = [];
  page.on("request", (request) => {
    const pathname = new URL(request.url()).pathname;
    if (/\/TabQrDialog(?:\.vue|-[^/]+\.js)$/.test(pathname)) qrRequests.push(pathname);
  });
  await page.goto("/");
  const tab = page.getByRole("tab", { name: "GitHub", exact: true });
  await expect(tab).toBeVisible();
  expect(qrRequests).toHaveLength(0);
  await tab.click({ button: "right" });
  expect(qrRequests).toHaveLength(0);
  await page.getByRole("menuitem", { name: "生成网页二维码" }).click();
  const dialog = page.getByRole("dialog", { name: "网页二维码" });
  await expect(dialog).toBeVisible();
  expect(qrRequests.length).toBeGreaterThan(0);
  await expect(dialog).toContainText("https://github.com/");
  await expect(dialog.locator("svg path")).toHaveAttribute("d", /^M4 4h1v1h-1z/);
  await expect(dialog.getByRole("button", { name: "关闭" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await page.getByRole("tab", { name: "New Tab", exact: true }).click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "生成网页二维码" })).toHaveCount(0);
});

test("closing the menu while the QR chunk loads leaves it closed", async ({ page }) => {
  let releaseRequest!: () => void;
  const holdRequest = new Promise<void>((resolve) => { releaseRequest = resolve; });
  await page.route(/\/TabQrDialog(?:\.vue|-[^/?]+\.js)(?:\?.*)?$/, async (route) => {
    await holdRequest;
    await route.continue();
  });

  await page.goto("/");
  const tab = page.getByRole("tab", { name: "GitHub", exact: true });
  await tab.click({ button: "right" });
  const action = page.getByRole("menuitem", { name: "生成网页二维码" });
  try {
    await action.click();
    await expect(action).toHaveAttribute("aria-disabled", "true");
    await page.keyboard.press("Escape");
    await expect(action).toHaveCount(0);
  } finally {
    releaseRequest();
  }
  await tab.click({ button: "right" });
  await expect(page.getByRole("dialog", { name: "网页二维码" })).toHaveCount(0);
  await action.click();
  await expect(page.getByRole("dialog", { name: "网页二维码" })).toBeVisible();
});

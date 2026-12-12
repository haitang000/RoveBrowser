import { expect, test } from "@playwright/test";

for (const platform of ["windows", "linux"] as const) {
  test(`external app requests use the permission surface on ${platform}`, async ({ page }) => {
    const answers: unknown[] = [];
    await page.exposeFunction("recordCommand", (raw: string) => {
      const command = JSON.parse(raw);
      if (command.type === "permissionAnswer") answers.push(command);
    });
    await page.goto("/");
    const state = await page.evaluate(async (path: string) =>
      (await import(path)).initialState(), "/src/lib/preview.ts");
    await page.addInitScript(({ platform, state }) => {
      const bridge = window as typeof window & { recordCommand: (raw: string) => void };
      window.__ERA_NATIVE__ = true;
      window.__ERA_INITIAL_STATE__ = state;
      window.__ERA_POPUP__ = platform === "windows";
      if (platform === "linux") window.__ERA_PLATFORM__ = "linux";
      window.ipc = { postMessage: (raw: string) => bridge.recordCommand(raw) };
    }, { platform, state });
    await page.reload();
    await page.waitForFunction(() => Boolean(window.__ERA_RECEIVE__));
    const ask = (id: string) => page.evaluate((id) => window.__ERA_RECEIVE__!({
      type: "permissionState", permissionTabs: [],
      permissionPrompt: { id, pane: { x: 260, y: 90, width: 800, height: 500 },
        external: { scheme: "mailto", source: "https://example.test", app: "Test mail" } },
    }), id);
    await ask("one");
    const prompt = page.getByRole("dialog", { name: "允许打开外部应用吗？" });
    await expect(prompt).toHaveClass(/permission-prompt/);
    await expect(prompt).toContainText("https://example.test");
    await expect(prompt).toContainText("mailto:");
    await expect(prompt).toContainText("Test mail");
    await expect(prompt.getByRole("checkbox")).toHaveCount(0);
    await prompt.getByRole("button", { name: "打开", exact: true }).click();
    await expect.poll(() => answers).toEqual([{ type: "permissionAnswer", id: "one", allowed: true, remember: false }]);
    await ask("two");
    await prompt.getByRole("button", { name: "取消", exact: true }).click();
    await expect.poll(() => answers.at(-1)).toEqual({ type: "permissionAnswer", id: "two", allowed: false, remember: false });
    await ask("three");
    await prompt.press("Escape");
    await expect.poll(() => answers.at(-1)).toEqual({ type: "permissionAnswer", id: "three", allowed: null, remember: false });
  });
}

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readdir, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "@playwright/test";
import { createLegacyNativeProfile } from "./native-profile-fixture.mjs";

const root = await mkdtemp(join(tmpdir(), "rove-private-test-"));
const server = createServer((req, res) => {
  res.setHeader("Content-Type", "text/html");
  res.end("<title>Isolation fixture</title>");
});
server.listen(0, "127.0.0.1");
await once(server, "listening");
const origin = "http://127.0.0.1:" + server.address().port;
const windows = [];
async function connect(port, url) {
  const endpoint = "http://127.0.0.1:" + port;
  for (let i = 0; i < 120; ++i) {
    const targets = await fetch(endpoint + "/json/list").then(r => r.json()).catch(() => []);
    if (targets.some(t => t.url === url)) {
      const browser = await chromium.connectOverCDP(endpoint);
      for (let n = 0; n < 50; ++n) {
        const page = browser.contexts().flatMap(c => c.pages()).find(p => p.url() === url);
        if (page) return page;
        await delay(100);
      }
      throw Error(JSON.stringify([port, targets.map(t => t.url), browser.contexts().map(c => c.pages().map(p => p.url()))]));
    }
    await delay(100);
  }
  throw Error("Missing renderer " + url);
}
async function launch(port, privateMode) {
  const child = spawn(resolve("native/target/debug/rove.exe"), privateMode ? ["--inprivate"] : [], {
    windowsHide: true, stdio: "inherit",
    env: { ...process.env, TEMP: root, TMP: root, ERA_DATA_DIR: root, ERA_DEBUG_PORT: String(port) },
  });
  const win = { child, exit: once(child, "exit") };
  windows.push(win);
  const ui = win.ui = await connect(port, "https://era.ui/index.html");
  const send = win.send = cmd => ui.evaluate(c => window.ipc.postMessage(JSON.stringify(c)), cmd);
  await ui.waitForSelector(".browser-shell", { timeout: 8000 });
  assert.equal(await ui.evaluate(() => window.__ERA_INPRIVATE__), privateMode);
  assert.equal(await ui.locator(".titlebar-identity .app-name").innerText(), "Rove");
  const popup = ui.context().pages().find(p => p.url().endsWith("?popup"));
  assert.ok(popup);
  await ui.locator(".browser-menu-trigger").click({ timeout: 5000 });
  await popup.locator("#browser-menu").waitFor({ timeout: 5000 });
  assert.equal(await popup.locator("#browser-menu button").filter({ hasText: "新建 InPrivate 窗口" }).count(), 1);
  assert.equal(await popup.locator("#browser-menu .space-menu-item").count(), privateMode ? 0 : 3);
  await popup.keyboard.press("Escape");
  if (privateMode) {
    await ui.waitForSelector(".private-page", { timeout: 5000 });
    assert.equal(await ui.locator(".space-name").innerText(), "InPrivate");
    assert.equal(await ui.locator(".browser-shell").evaluate(el => getComputedStyle(el).backgroundColor), "rgb(0, 0, 0)");
    assert.equal(await ui.locator(".space-name.editable, .favorites, .pinned-area, .workspace-hints").count(), 0);
    assert.equal(await ui.locator(".address-field .private-indicator").count(), 1);
    await popup.evaluate(() => {
      const post = window.ipc.postMessage.bind(window.ipc);
      window.inputRequests = [];
      window.ipc.postMessage = message => {
        const { type } = JSON.parse(message);
        if (type === "history" || type === "suggest") window.inputRequests.push(type);
        return post(message);
      };
    });
    await ui.locator(".private-page button").click({ timeout: 5000 });
    const field = popup.getByRole("combobox");
    await field.fill("private query", { timeout: 5000 });
    await popup.locator(".command-result").first().waitFor({ timeout: 5000 });
    await delay(250); // Allow both suggestion and history debounce intervals to expire.
    assert.deepEqual(await popup.evaluate(() => window.inputRequests), []);
    await field.press("Escape");
    await field.waitFor({ state: "hidden", timeout: 5000 });
    await send({ type: "theme" });
    await send({ type: "pin" });
  }
  await send({ type: "new", url: origin + "/" });
  win.page = await connect(port + 1, origin + "/");
  return win;
}
async function close(win) {
  await win.send({ type: "window", action: "close" }).catch(() => {});
  assert.deepEqual(await Promise.race([win.exit, delay(8000, null, { ref: false })]), [0, null]);
}
const read = win => win.page.evaluate(() => [document.cookie, localStorage.getItem("test")]);
const write = (win, value) => win.page.evaluate(v => {
  document.cookie = "test=" + v;
  localStorage.setItem("test", v);
}, value);
try {
  createLegacyNativeProfile(root, { askBeforeQuit: false, autoCheckUpdates: false, devtoolsMcp: false });
  const normal = await launch(19780, false);
  await write(normal, "ordinary");
  const first = await launch(19782, true);
  assert.deepEqual(await read(first), ["", null]);
  await write(first, "private");
  assert.deepEqual(await read(first), ["test=private", "private"]);
  assert.deepEqual(await read(normal), ["test=ordinary", "ordinary"]);
  const second = await launch(19784, true);
  assert.deepEqual(await read(second), ["", null]);
  const profiles = (await readdir(root)).filter(s => s.startsWith("Rove-InPrivate-"));
  assert.equal(profiles.length, 2);
  for (const dir of profiles) assert.ok(!(await readdir(join(root, dir))).includes("era.sqlite"));
  second.child.kill();
  await second.exit;
  await close(first);
  for (let i = 0; i < 150 && (await readdir(root)).some(s => profiles.includes(s)); i++) await delay(100);
  assert.ok(!(await readdir(root)).some(s => profiles.includes(s)));
  await close(normal);
  console.log("InPrivate isolation and cleanup passed");
} finally {
  for (const { child } of windows) if (child.exitCode == null) child.kill();
  server.close();
  await rm(root, { recursive: true, force: true, maxRetries: 12, retryDelay: 100 });
}

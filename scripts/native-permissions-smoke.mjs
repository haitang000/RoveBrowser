// Uses WebView2 permission requests from a real loopback site. Camera checks
// use WebView2's test device in a temporary profile.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import { chromium } from "@playwright/test";
import { createLegacyNativeProfile } from "./native-profile-fixture.mjs";

const cameraResults = [];
const server = createServer((request, res) => {
  const url = new URL(request.url, "http://localhost");
  if (url.pathname === "/camera-result") {
    cameraResults.push(JSON.parse(url.searchParams.get("result")));
    res.writeHead(204).end();
    return;
  }
  res.setHeader("Content-Type", "text/html; charset=utf-8");
  if (url.pathname === "/camera") {
    res.end(`<iframe src="http://localhost:${server.address().port}/camera-frame" allow="camera"></iframe>`);
    return;
  }
  if (url.pathname === "/camera-frame") {
    res.end(`<!doctype html><video autoplay muted playsinline></video>
      <script>
        async function preview() {
          const result = {};
          let stream;
          try {
            stream = await navigator.mediaDevices.getUserMedia({ video: true });
            const video = document.querySelector('video');
            result.userActivation = navigator.userActivation.isActive;
            video.srcObject = stream;
            await video.play();
            await new Promise(resolve => video.requestVideoFrameCallback(resolve));
            result.width = video.videoWidth;
          } catch (error) {
            result.error = error.name;
          } finally {
            stream?.getTracks().forEach(track => track.stop());
            await fetch('/camera-result?result=' + encodeURIComponent(JSON.stringify(result)));
          }
        }
        preview();
      </script>`);
    return;
  }
  const embed = request.url === "/embed"
    ? `<iframe name="embedded" src="http://localhost:${server.address().port}/frame" allow="geolocation"></iframe>`
    : "";
  res.end(`<!doctype html><title>Permission fixture</title>
    <a href="ms-settings:display?private-data">Open fixture app</a>
    <a href="rove-fixture-app:private-data" target="_blank">Open fixture app in new window</a>
    <button id="notifications">Request notifications</button>
    <button id="screen">Share screen</button>
    <button id="location">Request location</button>${embed}
    <script>
      document.getElementById('notifications').onclick = async () => { document.title = await Notification.requestPermission(); };
      document.getElementById('screen').onclick = async () => {
        try { (await navigator.mediaDevices.getDisplayMedia()).getTracks().forEach(track => track.stop()); }
        catch (error) { document.title = error.name; }
      };
      document.getElementById('location').onclick = () => navigator.geolocation.getCurrentPosition(
        () => { document.title = 'location allowed'; },
        error => { document.title = 'location ' + error.code; }
      );
    </script>`);
});
server.listen(0, "127.0.0.1");
await once(server, "listening");
const host = server.address().port;
const origin = `http://127.0.0.1:${host}`;
const address = `${origin}/permission`;
const otherAddress = `http://localhost:${host}/other`;
const debugPort = Number(process.env.ERA_SMOKE_PORT || 19822);
const profile = await mkdtemp(join(tmpdir(), "rove-native-permissions-"));
createLegacyNativeProfile(profile);
let app, shell, popup, pages;

async function until(find, label) {
  for (let attempt = 0; attempt < 150; attempt++) {
    const result = await find().catch(() => undefined);
    if (result) return result;
    await wait(100);
  }
  throw Error(`Timed out: ${label}`);
}

function connect(port) {
  return until(() => chromium.connectOverCDP(`http://127.0.0.1:${port}`, { timeout: 1000 }), `debugger on ${port}`);
}

async function launch() {
  app = spawn(resolve(process.env.ERA_SMOKE_EXE || "native/target/debug/rove.exe"), [], {
    env: {
      ...process.env,
      ERA_DATA_DIR: profile,
      ERA_DEBUG_PORT: String(debugPort),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--use-fake-device-for-media-stream",
    },
    windowsHide: true,
    stdio: ["ignore", "ignore", "inherit"],
  });
  const browser = await connect(debugPort);
  [shell, popup] = await until(async () => {
    const targets = browser.contexts().flatMap((context) => context.pages());
    const main = targets.find((page) => page.url() === "https://era.ui/index.html");
    const floating = targets.find((page) => page.url().endsWith("?popup"));
    if (main && floating) return [main, floating];
  }, "trusted browser surfaces");
  await shell.locator(".sidebar").waitFor({ timeout: 10000 });
  pages = undefined;
}

async function stop() {
  if (!app || app.exitCode !== null) return;
  const exited = once(app, "exit");
  app.kill();
  await exited;
}

function send(command) {
  return shell.evaluate((value) => window.ipc.postMessage(JSON.stringify(value)), command);
}

async function pageAt(url) {
  if (!pages) pages = await connect(debugPort + 1);
  return until(async () => pages.contexts().flatMap((context) => context.pages())
    .find((page) => page.url() === url), url);
}

async function ask(page) {
  await page.getByRole("button", { name: "Request notifications" }).click();
}

async function expectTitle(page, value) {
  await until(async () => (await page.title()) === value, `notification result ${value}`);
}

async function openPermission(name) {
  await send({ type: "settingsOpen", pane: "privacy" });
  const overview = shell.getByRole("region", { name: "网站权限", exact: true });
  if (name === "屏幕共享") await overview.getByRole("button", { name: "更多权限" }).click();
  await overview.getByRole("button", { name, exact: true }).click();
  return shell.getByRole("region", { name, exact: true });
}

try {
  await launch();
  await send({ type: "new", url: address });
  let site = await pageAt(address);
  const card = () => popup.getByRole("dialog", { name: "允许显示通知吗？" });
  await ask(site);
  await card().waitFor({ timeout: 8000 });
  assert.match(await card().innerText(), new RegExp(`${host}`));
  await card().getByRole("checkbox").uncheck();
  await card().getByRole("button", { name: "不允许", exact: true }).click();
  await expectTitle(site, "denied");
  await card().waitFor({ state: "hidden" });

  await Promise.all([site.waitForEvent("domcontentloaded"), send({ type: "reload" })]);
  await ask(site);
  await card().waitFor({ timeout: 8000 });
  await send({ type: "new", url: otherAddress });
  const other = await pageAt(otherAddress);
  await card().waitFor({ state: "hidden", timeout: 8000 });
  const pendingTab = shell.getByRole("tab", { name: /有权限请求/ });
  await pendingTab.waitFor({ timeout: 8000 });
  await pendingTab.click();
  await card().waitFor({ timeout: 8000 });
  await card().getByRole("button", { name: "允许", exact: true }).click();
  await expectTitle(site, "granted");

  await shell.getByTitle(otherAddress, { exact: true }).click();
  await ask(other);
  await card().waitFor({ timeout: 8000 });
  assert.match(await card().innerText(), /http:\/\/localhost:/);
  await card().press("Escape");
  await card().waitFor({ state: "hidden", timeout: 8000 });

  await openPermission("通知");
  const askNotifications = () => shell.getByRole("radio", { name: "网站可以请求发送通知" });
  const blockNotifications = () => shell.getByRole("radio", { name: "阻止网站发送通知" });
  assert.equal(await askNotifications().isChecked(), true);
  await blockNotifications().check();
  await send({ type: "new", url: `${otherAddress}?blocked` });
  const blocked = await pageAt(`${otherAddress}?blocked`);
  await ask(blocked);
  await expectTitle(blocked, "denied");
  assert.equal(await card().count(), 0);

  await stop();
  await launch();
  await send({ type: "new", url: `${address}?restart` });
  site = await pageAt(`${address}?restart`);
  await ask(site);
  await expectTitle(site, "granted");
  assert.equal(await card().count(), 0);

  const notifications = await openPermission("通知");
  const rule = notifications.getByRole("combobox", { name: `更改 ${origin} 的权限` });
  await rule.waitFor({ timeout: 8000 });
  assert.equal(await blockNotifications().isChecked(), true);
  assert.equal(await rule.inputValue(), "allow");
  await rule.selectOption({ label: "使用默认设置" });
  await rule.waitFor({ state: "detached", timeout: 8000 });
  await send({ type: "new", url: `${address}?reset` });
  site = await pageAt(`${address}?reset`);
  await ask(site);
  await expectTitle(site, "denied");
  assert.equal(await card().count(), 0);

  await openPermission("通知");
  await notifications.getByRole("group", { name: "允许的网站" }).getByRole("button", { name: "添加" }).click();
  const add = shell.getByRole("dialog", { name: "添加允许的网站" });
  await add.getByRole("textbox", { name: "网站地址" }).fill(origin);
  await add.getByRole("button", { name: "添加" }).click();
  await rule.waitFor({ timeout: 8000 });
  await send({ type: "new", url: `${address}?explicit-allow` });
  site = await pageAt(`${address}?explicit-allow`);
  await ask(site);
  await expectTitle(site, "granted");

  await openPermission("通知");
  await rule.selectOption({ label: "使用默认设置" });
  await rule.waitFor({ state: "detached", timeout: 8000 });
  await askNotifications().check();
  await send({ type: "new", url: `${address}?ask` });
  site = await pageAt(`${address}?ask`);
  await ask(site);
  await card().waitFor({ timeout: 8000 });
  await card().getByRole("button", { name: "暂不处理" }).click();
  await card().waitFor({ state: "hidden", timeout: 8000 });

  await site.getByRole("button", { name: "Share screen" }).click();
  const screen = popup.getByRole("dialog", { name: "允许共享屏幕吗？" });
  await screen.waitFor({ timeout: 8000 });
  assert.equal(await screen.getByRole("checkbox").count(), 0);
  await screen.getByRole("button", { name: "不允许", exact: true }).click();
  await expectTitle(site, "NotAllowedError");

  await send({ type: "new", url: `${origin}/embed` });
  const embed = await pageAt(`${origin}/embed`);
  const frame = await until(async () => embed.frame({ name: "embedded", url: /\blocalhost:/ }), "embedded frame");
  await frame.evaluate(() => document.getElementById("location").click());
  const location = popup.getByRole("dialog", { name: "允许访问你的位置吗？" });
  await location.waitFor({ timeout: 8000 });
  assert.match(await location.innerText(), /http:\/\/localhost:\d+\s*嵌入在 http:\/\/127\.0\.0\.1:\d+/);
  await location.getByRole("button", { name: "不允许", exact: true }).click();
  await until(async () => embed.frame({ name: "embedded" })?.evaluate(() => document.title === "location 1"), "embedded location denial");

  await ask(embed);
  await card().waitFor({ timeout: 8000 });
  await Promise.all([embed.waitForEvent("domcontentloaded"), send({ type: "reload" })]);
  await card().waitFor({ state: "hidden", timeout: 8000 });

  const camera = popup.getByRole("dialog", { name: "允许使用摄像头吗？" });
  await send({ type: "new", url: `${origin}/camera` });
  await camera.waitFor({ timeout: 8000 });
  assert.match(await camera.innerText(), /http:\/\/localhost:\d+\s*嵌入在 http:\/\/127\.0\.0\.1:\d+/);
  await camera.getByRole("checkbox").uncheck();
  await camera.getByRole("button", { name: "不允许", exact: true }).click();
  assert.deepEqual(await until(async () => cameraResults.shift(), "embedded camera denial"), { error: "NotAllowedError" });

  await send({ type: "reload" });
  await camera.waitFor({ timeout: 8000 });
  await camera.getByRole("checkbox").uncheck();
  await camera.getByRole("button", { name: "允许", exact: true }).click();
  const preview = await until(async () => cameraResults.shift(), "embedded camera preview");
  assert.equal(preview.error, undefined);
  assert.equal(preview.userActivation, false);
  assert.ok(preview.width > 0, "the embedded camera preview received a video frame");

  const screenSettings = await openPermission("屏幕共享");
  await screenSettings.getByRole("radio", { name: "阻止网站共享屏幕" }).check();
  await send({ type: "new", url: `${address}?screen-blocked` });
  site = await pageAt(`${address}?screen-blocked`);
  await site.getByRole("button", { name: "Share screen" }).click();
  await expectTitle(site, "NotAllowedError");
  assert.equal(await screen.count(), 0);
  const externalAddress = address + "?external";
  await send({ type: "new", url: externalAddress });
  const externalPage = await pageAt(externalAddress);
  const external = popup.getByRole("dialog", { name: "允许打开外部应用吗？" });
  const links = ["Open fixture app in new window", "Open fixture app"];
  // A canceled external navigation can leave the automation transport waiting
  // for a load event; capture both click points while the test page is settled.
  const points = await Promise.all(links.map(name => externalPage.getByRole("link", { name, exact: true }).boundingBox()));
  for (const [index, label] of links.entries()) {
    const { x, y, width, height } = points[index];
    await externalPage.mouse.click(x + width / 2, y + height / 2);
    await external.waitFor({ timeout: 8000 });
    assert.match(await external.innerText(), label.endsWith("new window") ? /rove-fixture-app:/ : /ms-settings:/);
    assert.ok((await external.innerText()).includes(origin));
    assert.ok(!(await external.innerText()).includes("private-data"));
    if (!label.endsWith("new window")) {
      assert.ok(!(await external.innerText()).includes("未识别到默认应用"), "Windows resolves the Settings app's friendly name");
    }
    assert.equal(await external.getByRole("checkbox").count(), 0);
    if (label.endsWith("new window")) await external.press("Escape");
    else await external.getByRole("button", { name: "取消", exact: true }).click();
    await external.waitFor({ state: "hidden", timeout: 8000 });
    assert.equal(externalPage.url(), externalAddress);
  }
  console.log("Native permission defaults, saved-rule priority, persistence, navigation, screen sharing, and embedded camera and origin checks passed.");
} finally {
  await stop();
  server.close();
}

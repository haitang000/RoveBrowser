// Exercise painted split viewports with two real WebView2 controllers.
import assert from 'node:assert/strict';
import { createLegacyNativeProfile } from './native-profile-fixture.mjs';
import { chromium } from '@playwright/test';
import { execFile, spawn } from 'node:child_process';
import { once } from 'node:events';
import { createServer } from 'node:http';
import { access, mkdtemp, mkdir, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { promisify } from 'node:util';
import { DatabaseSync } from 'node:sqlite';
import { checkSplitResize } from './native-split-checks.mjs';

const profile = await mkdtemp(join(tmpdir(), 'rove-split-'));
createLegacyNativeProfile(profile, { devtoolsMcp: false, askBeforeQuit: false, shortcuts: {
  swapSplit: { key: 89, ctrl: true, shift: true, alt: false },
} });
const port = Number(process.env.ERA_SMOKE_PORT || 19876);
const output = resolve(process.env.ERA_SMOKE_OUTPUT || 'test-results/native-split');
await mkdir(output, { recursive: true });
const hits = {};
const input = promisify(execFile);
const server = createServer((req, res) => {
  hits[req.url] = (hits[req.url] || 0) + 1;
  const right = req.url === '/right';
  res.setHeader('Content-Type', 'text/html; charset=utf-8');
  res.end(`<!doctype html><title>${right ? 'Right' : 'Left'} split fixture</title>
    <style>html{background:${right ? '#385743' : '#164e63'};color:white;font:24px system-ui}
    body{margin:32px}h1{font-size:32px}</style>
    <h1>${right ? 'Right' : 'Left'} live page</h1><p>Viewport: <b id="width"></b>px</p>
    <p>Frames: <b id="frames"></b></p><script>let frame=0;function tick(){
    document.querySelector('#width').textContent=innerWidth;
    document.querySelector('#frames').textContent=++frame;requestAnimationFrame(tick)}tick();</script>`);
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const base = `http://127.0.0.1:${server.address().port}`;
async function waitFor(fn, label) {
  for (let i = 0; i < 150; i++) {
    try { const result = await fn(); if (result) return result; } catch {}
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  throw Error('Timed out: ' + label);
}
let child, uiBrowser, pageBrowser, ui;
async function launch() {
  child = spawn(resolve(process.env.ERA_SMOKE_EXE || 'native/target/debug/rove.exe'), [], {
    env: { ...process.env, ERA_DATA_DIR: profile, ERA_DEBUG_PORT: String(port) },
    windowsHide: true, stdio: 'pipe',
  });
  child.stderr.on('data', data => process.stderr.write(data));
  uiBrowser = await waitFor(() => chromium.connectOverCDP(`http://127.0.0.1:${port}`), 'UI debugger');
  ui = await waitFor(() => uiBrowser.contexts().flatMap(c => c.pages()).find(p => p.url() === 'https://era.ui/index.html'), 'shell');
  await ui.waitForSelector('.sidebar');
}
async function stop() {
  const exited = child && child.exitCode === null && child.signalCode === null && once(child, 'exit');
  if (exited) child.kill();
  await exited;
  await pageBrowser?.close().catch(() => {});
  await uiBrowser?.close().catch(() => {});
  child = uiBrowser = pageBrowser = undefined;
}
async function closeAfterFinalResize(left, right, ratio) {
  const exited = once(child, 'exit');
  try {
    // Do not wait on SQLite between the last divider commit and the normal
    // close. The pending session write must be flushed by the exit path.
    await ui.evaluate(({ left, right, ratio }) => {
      window.ipc.postMessage(JSON.stringify({ type: 'splitRatio', id: left, other: right, ratio }));
      window.ipc.postMessage(JSON.stringify({ type: 'window', action: 'close' }));
    }, { left, right, ratio });
  } catch (error) {
    if (!/closed|disconnect/i.test(error.message)) throw error;
  }
  let timer;
  try {
    const [code, signal] = await Promise.race([exited, new Promise((_, reject) => {
      timer = setTimeout(() => reject(Error('Rove did not close after the divider resize')), 10000);
    })]);
    assert.equal(signal, null);
    assert.equal(code, 0);
  } finally {
    clearTimeout(timer);
  }
  await stop();
}
function savedState() {
  const db = new DatabaseSync(join(profile, 'era.sqlite'), { readOnly: true });
  try { return JSON.parse(db.prepare('SELECT json FROM session WHERE id=1').get().json); }
  finally { db.close(); }
}
function savedRatio(left, right) {
  const pair = savedState().splitRatios?.find(pair =>
    pair.left === left && pair.right === right || pair.left === right && pair.right === left);
  return pair && (pair.left === left ? pair.ratio : 1 - pair.ratio);
}
const send = command => ui.evaluate(command => window.ipc.postMessage(JSON.stringify(command)), command);
const connectPages = () => waitFor(() => chromium.connectOverCDP(`http://127.0.0.1:${port + 1}`), 'page debugger');
const site = path => waitFor(() => pageBrowser.contexts().flatMap(c => c.pages()).find(p => p.url() === base + path), path);
async function splitByDrag(left, rightId) {
  const from = await ui.locator(`.tab-list [data-tab-id="${rightId}"]`).boundingBox();
  const area = await ui.locator('.page-area').boundingBox();
  const viewport = await ui.evaluate(() => ({ width: innerWidth, height: innerHeight }));
  const tabDropInput = action => input('powershell.exe', [
    '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', resolve('scripts/real-keys.ps1'),
    '-ProcessId', String(child.pid), '-Action', action,
    '-FromXFrac', String((from.x + 45) / viewport.width), '-FromYFrac', String((from.y + from.height / 2) / viewport.height),
    '-xFrac', String((area.x + area.width * 0.75) / viewport.width), '-yFrac', String((area.y + area.height / 2) / viewport.height),
  ], { windowsHide: true, timeout: 15000 });
  await left.evaluate(() => {
    window.tabDropClicks = 0;
    window.tabDropMarker = crypto.randomUUID();
    addEventListener('pointerdown', () => window.tabDropClicks++);
  });
  const marker = await left.evaluate(() => window.tabDropMarker);
  const cancelled = tabDropInput('cancel-tab-drag');
  try {
    await ui.locator('.split-drop-target').waitFor({ timeout: 5000 });
    assert.equal(await left.evaluate(() => document.visibilityState), 'visible');
  } finally {
    await cancelled;
  }
  await ui.locator('.split-drop-target').waitFor({ state: 'detached' });
  assert.equal(await ui.locator('.split-divider').count(), 0, 'Esc cancels the drop');
  await tabDropInput('click-page');
  await waitFor(() => left.evaluate(() => window.tabDropClicks === 1), 'live page receives clicks after cancelling');
  await tabDropInput('drag-tab');
  await ui.locator('.split-divider').waitFor({ timeout: 5000 });
  await ui.locator('.split-drop-target').waitFor({ state: 'detached' });
  assert.equal(await left.evaluate(() => window.tabDropMarker), marker, 'dragging keeps the live page document');
}
try {
  await launch();
  await send({ type: 'navigate', url: base + '/left' });
  pageBrowser = await connectPages();
  const left = await site('/left'); await left.waitForSelector('h1');
  const leftId = await ui.getByRole('tab', { selected: true }).getAttribute('data-tab-id');
  await send({ type: 'new', url: base + '/right' });
  const right = await site('/right'); await right.waitForSelector('h1');
  const rightId = await ui.getByRole('tab', { selected: true }).getAttribute('data-tab-id');
  await send({ type: 'activate', id: leftId });
  await waitFor(async () => (await ui.getByRole('tab', { selected: true }).getAttribute('data-tab-id')) === leftId, 'primary activation');
  // Allow the viewport and restart checks to run without taking desktop focus.
  if (process.env.ERA_SMOKE_IPC_SPLIT === '1') {
    await send({ type: 'split', id: leftId, other: rightId });
    await ui.locator('.split-divider').waitFor();
  } else {
    await splitByDrag(left, rightId);
  }
  const splitTab = ui.getByRole('tab', { name: '分屏：Left split fixture / Right split fixture', selected: true });
  await splitTab.waitFor();
  assert.equal(await splitTab.locator('.tab-label .tab-close').count(), 2);
  assert.equal(await ui.locator('.tab-list').getByRole('tab', { name: 'Right split fixture', exact: true }).count(), 0);
  const widths = await ui.locator('.webview-slot').evaluateAll(slots => slots.map(slot => slot.getBoundingClientRect().width));
  await waitFor(async () => {
    const viewports = await Promise.all([left, right].map(page => page.evaluate(() => innerWidth)));
    return viewports.every((width, index) => Math.abs(width - widths[index]) <= 1);
  }, 'split entry commits both viewports');
  if (process.env.ERA_SMOKE_REAL_SWAP_KEY === '1') {
    // CDP keys bypass AcceleratorKeyPressed. Test a physical chord before
    // opening menus or measuring animations, then restore the fixture order.
    await input('powershell.exe', [
      '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', resolve('scripts/real-keys.ps1'),
      '-ProcessId', String(child.pid), '-Action', 'ctrl-shift-y', '-xFrac', '0.75',
    ], { windowsHide: true, timeout: 15000 });
    await waitFor(async () => (await ui.getByRole('tab', { selected: true }).getAttribute('data-tab-id')) === rightId, 'split swapped by WebView2 accelerator');
    await ui.locator('.split-divider').waitFor();
    await send({ type: 'swapSplit', id: rightId, other: leftId });
    await splitTab.waitFor();
  }
  if (process.env.ERA_SMOKE_REVIEW === '1') {
    await ui.evaluate(() => {
      window.__nativeSplitEvents = [];
      const receive = window.__ERA_RECEIVE__;
      window.__ERA_RECEIVE__ = event => {
        if (event.type === 'splitResize') window.__nativeSplitEvents.push(event);
        receive(event);
      };
    });
    console.log(JSON.stringify({ reviewReady: true, pid: child.pid, port, output }));
    for (let i = 0; i < 300; i++) {
      if (await access(join(output, 'resume')).then(() => true, () => false)) break;
      await new Promise(resolve => setTimeout(resolve, 1000));
    }
    console.log(JSON.stringify({ nativeMouseEvents: await ui.evaluate(() => window.__nativeSplitEvents) }));
  }
  const metrics = await checkSplitResize(ui, [left, right], { waitFor, capturePaints: true });
  const rightPane = ui.getByRole('region', { name: '右侧窗格' });
  const popup = await waitFor(() => ui.context().pages().find(p => p.url().endsWith('?popup')), 'popup renderer');
  assert.equal(await ui.locator('.titlebar').count(), 0);
  await rightPane.getByRole('button', { name: '搜索或输入地址' }).click();
  const field = popup.getByRole('combobox');
  await field.waitFor();
  assert.equal(await field.inputValue(), base + '/right');
  await field.fill(base + '/right-next');
  await field.press('Enter');
  await right.waitForURL(base + '/right-next');
  assert.equal(left.url(), base + '/left');
  await rightPane.getByRole('button', { name: '后退' }).click();
  await right.waitForURL(base + '/right');
  await rightPane.getByRole('button', { name: '前进' }).click();
  await right.waitForURL(base + '/right-next');
  const reloads = hits['/right-next'];
  const leftLoads = hits['/left'];
  await rightPane.getByRole('button', { name: '刷新' }).click();
  await waitFor(() => hits['/right-next'] > reloads, 'right pane refresh');
  assert.equal(hits['/left'], leftLoads);

  const draggedRatio = await waitFor(() => savedRatio(leftId, rightId), 'drag ratio written to SQLite');
  const key = draggedRatio >= 0.5 ? 'ArrowLeft' : 'ArrowRight';
  const expected = draggedRatio + (key === 'ArrowRight' ? 0.05 : -0.05);
  await ui.locator('.split-divider').press(key);
  await waitFor(() => Math.abs(savedRatio(leftId, rightId) - expected) < 0.001, 'keyboard ratio written to SQLite');
  await send({ type: 'swapSplit', id: leftId, other: rightId });
  await waitFor(async () => (await ui.getByRole('tab', { selected: true }).getAttribute('data-tab-id')) === rightId, 'split swapped');
  await waitFor(() => savedState().activeTab === rightId, 'swapped order written to SQLite');
  await send({ type: 'sidebarWidth', width: 312 });
  await waitFor(() => savedState().sidebarWidth === 312, 'custom sidebar width persisted');
  const finalRatio = 1 - expected >= 0.5 ? 0.37 : 0.63;
  await closeAfterFinalResize(rightId, leftId, finalRatio);
  assert.ok(Math.abs(savedRatio(rightId, leftId) - finalRatio) < 0.001, 'normal exit flushes the last divider position');
  await launch();
  pageBrowser = await connectPages();
  const restoredPanes = await Promise.all([site('/right-next'), site('/left')]);
  await ui.locator('.split-divider').waitFor();
  await waitFor(async () => (await ui.getByRole('tab', { selected: true }).getAttribute('data-tab-id')) === rightId,
    'relaunch restores the swapped left tab as primary');
  await ui.waitForFunction(() => document.querySelector('.sidebar-track').offsetWidth === 312);
  const verifyPaneRatio = label => waitFor(async () => {
    const slots = await ui.locator('.webview-slot').evaluateAll(slots => slots.map(slot => slot.getBoundingClientRect().width));
    // A narrow window can temporarily constrain the saved ratio to a 260px pane.
    const available = slots[0] + slots[1];
    const minimum = Math.min(available / 2, Math.max(260, available * 0.2));
    const target = Math.max(minimum, Math.min(available - minimum, available * finalRatio));
    if (Math.abs(slots[0] - target) > 1) return false;
    const widths = await Promise.all(restoredPanes.map(page => page.evaluate(() => innerWidth)));
    return widths.every((width, index) => Math.abs(width - slots[index]) <= 1);
  }, label);
  await verifyPaneRatio('relaunch applies the swapped proportions to both WebView2 viewports');
  await send({ type: 'sidebarWidth', width: 420 });
  await waitFor(async () => await ui.locator('.sidebar-track').evaluate(track =>
    track.getBoundingClientRect().width) === 420, 'sidebar adjusted');
  await verifyPaneRatio('sidebar width changes preserve the restored WebView2 proportions');
  await send({ type: 'sidebarWidth', width: 312 });
  await ui.waitForFunction(() => document.querySelector('.sidebar-track').offsetWidth === 312);
  await verifyPaneRatio('preferred proportions return when the sidebar shrinks');
  await ui.getByRole('region', { name: '右侧窗格' }).getByRole('button', { name: '关闭分屏' }).click();
  await ui.locator('.titlebar').waitFor();
  const report = { passed: true, profile, hits, ...metrics };
  await mkdir(output, { recursive: true });
  await writeFile(join(output, 'result.json'), JSON.stringify(report, null, 2));
  console.log(JSON.stringify(report));
} finally {
  await stop();
  server.close();
}

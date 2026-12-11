// Verify the actual Peek overlay and the two WebView2 controllers on Windows.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { chromium } from '@playwright/test';
import { createLegacyNativeProfile } from './native-profile-fixture.mjs';

const profile = await mkdtemp(join(tmpdir(), 'rove-peek-split-'));
createLegacyNativeProfile(profile);
const hits = new Map();
const server = createServer((req, res) => {
  hits.set(req.url, (hits.get(req.url) ?? 0) + 1);
  res.setHeader('Content-Type', 'text/html; charset=utf-8');
  res.end('<!doctype html><title>' + req.url.slice(1) + '</title><a href="/right">Open preview</a><div style="height:2000px"></div>');
});
await new Promise(done => server.listen(0, '127.0.0.1', done));
const base = 'http://127.0.0.1:' + server.address().port;
const port = Number(process.env.ERA_SMOKE_PORT || 19906);
let child, chrome, sites;

async function waitFor(predicate, label) {
  const until = Date.now() + 15000;
  while (Date.now() < until) {
    const result = await predicate().catch(() => false);
    if (result) return result;
    await new Promise(done => setTimeout(done, 100));
  }
  throw new Error('Timed out: ' + label);
}
const findPage = (browser, predicate, label) => waitFor(async () =>
  browser.contexts().flatMap(context => context.pages()).find(page => predicate(page.url())), label);

try {
  child = spawn(resolve(process.env.ERA_SMOKE_EXE || 'native/target/debug/rove.exe'), [], {
    env: { ...process.env, ERA_DATA_DIR: profile, ERA_DEBUG_PORT: String(port) },
    windowsHide: true,
    stdio: ['ignore', 'ignore', 'inherit'],
  });
  const connect = number => waitFor(() => chromium.connectOverCDP('http://127.0.0.1:' + number), 'WebView2 debugger ' + number);
  chrome = await connect(port);
  const ui = await findPage(chrome, url => url === 'https://era.ui/index.html', 'Rove shell');
  await ui.waitForSelector('.sidebar');
  await ui.evaluate(() => {
    window.__peekTestState = window.__ERA_INITIAL_STATE__;
    const receive = window.__ERA_RECEIVE__;
    window.__ERA_RECEIVE__ = event => {
      if (event.type === 'state') window.__peekTestState = event.state;
      receive(event);
    };
  });
  const pair = () => ui.evaluate(() => {
    const state = window.__peekTestState;
    return [state.activeTab, state.tabs.find(tab => tab.id === state.activeTab)?.splitWith];
  });
  const send = command => ui.evaluate(command => window.ipc.postMessage(JSON.stringify(command)), command);
  const popup = await findPage(chrome, url => url.endsWith('?popup'), 'Peek renderer');
  await send({ type: 'navigate', url: base + '/left' });
  sites = await connect(port + 1);
  const left = await findPage(sites, url => url === base + '/left', 'source page');
  const [leftId] = await pair();
  await left.evaluate(() => { window.__leftMarker = 'source'; });
  await left.getByRole('link', { name: 'Open preview' }).click({ modifiers: ['Shift'] });
  const layer = popup.locator('.peek-layer');
  await layer.and(popup.locator('[data-phase="open"]')).waitFor();
  const right = await findPage(sites, url => url === base + '/right', 'preview page');
  await right.waitForLoadState('load');
  const rightId = await layer.getAttribute('data-peek-id');
  const count = hits.get('/right');
  await right.evaluate(() => { window.__rightMarker = 'preview'; scrollTo(0, 400); });
  const button = popup.getByRole('button', { name: '在右侧并排打开' });
  await button.click();
  await layer.waitFor({ state: 'hidden' });
  await ui.locator('.split-divider').waitFor();
  const widths = await ui.locator('.page-pane > .webview-slot').evaluateAll(slots =>
    slots.map(slot => slot.getBoundingClientRect().width));
  await waitFor(async () => {
    const layouts = await Promise.all([left, right].map(page =>
      page.evaluate(() => ({ width: innerWidth, visible: document.visibilityState === 'visible' }))));
    return layouts.every(({ width, visible }, index) => visible && Math.abs(width - widths[index]) <= 1);
  }, 'both native viewports shown in the two split slots');
  assert.deepEqual(await pair(), [leftId, rightId]);
  assert.equal(await left.evaluate(() => window.__leftMarker), 'source');
  assert.equal(await right.evaluate(() => window.__rightMarker), 'preview');
  assert(await right.evaluate(() => scrollY) > 200);
  assert.equal(hits.get('/right'), count);

  await send({ type: 'peekOpen', url: base + '/third' });
  await layer.and(popup.locator('[data-phase="open"]')).waitFor();
  assert.equal(await button.count(), 0);
  assert(await popup.getByRole('button', { name: '将预览转为标签页' }).isVisible());
  await send({ type: 'peekSplit', id: await layer.getAttribute('data-peek-id') });
  await send({ type: 'peekClose' });
  await layer.waitFor({ state: 'hidden' });
  assert.deepEqual(await pair(), [leftId, rightId]);
  console.log('PASS: Windows Peek converts to the right pane without reloading or replacing an existing split');
} finally {
  if (child?.exitCode === null && child.signalCode === null) {
    const exited = once(child, 'exit');
    child.kill();
    await exited;
  }
  await sites?.close().catch(() => {});
  await chrome?.close().catch(() => {});
  server.close();
}

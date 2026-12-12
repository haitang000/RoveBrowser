// Measure warm activations with real, loopback-only WebView2 documents.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createServer } from 'node:http';
import { mkdtemp, mkdir, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { chromium } from '@playwright/test';
import { createLegacyNativeProfile } from './native-profile-fixture.mjs';

const executable = resolve(process.env.ERA_PERF_EXE || 'native/target/debug/rove.exe');
const count = Number(process.env.ERA_PERF_TABS || 20);
const rounds = Number(process.env.ERA_PERF_ROUNDS || 60);
const port = Number(process.env.ERA_PERF_PORT || 19936);
assert(Number.isInteger(count) && count >= 2 && count <= 100);
assert(Number.isInteger(rounds) && rounds > 0 && rounds <= 500);
const output = resolve(process.env.ERA_PERF_OUTPUT || 'test-results/native-tab-switch');
await mkdir(output, { recursive: true });
const profile = await mkdtemp(join(tmpdir(), 'rove-tab-switch-'));
const seen = new Map();
const loads = new Map();
const server = createServer((req, res) => {
  const url = new URL(req.url, 'http://127.0.0.1');
  const i = Number(url.searchParams.get('i'));
  if (url.pathname === '/frame') {
    const stamps = { shown: Number(url.searchParams.get('shown')), frame: Number(url.searchParams.get('t')) };
    if (stamps.shown && stamps.frame) seen.set(i, stamps);
    res.writeHead(204).end();
  } else if (/^\/page\/\d+$/.test(url.pathname)) {
    const index = Number(url.pathname.split('/').at(-1));
    loads.set(index, (loads.get(index) || 0) + 1);
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
    const cards = Array.from({ length: 36 }, (_, item) => '<article><h2>Card ' + item + '</h2><p>Local article text. No external network.</p></article>').join('');
    res.end(`<!doctype html><title>Fixture ${index}</title>
      <style>body{background:hsl(${index * 23 % 360} 35% 84%);font:16px system-ui;margin:24px}main{display:grid;grid-template-columns:repeat(4,1fr);gap:16px}article{padding:16px;border-radius:12px;background:white}</style>
      <h1>Local tab ${index}</h1><main>${cards}</main>
      <script>
      let activation = 0;
      function report() {
        const ticket = ++activation;
        if (document.hidden) return;
        const shown = performance.timeOrigin + performance.now();
        requestAnimationFrame(() => requestAnimationFrame(() => {
          if (ticket === activation && !document.hidden) fetch('/frame?i=${index}&shown=' + shown + '&t=' + (performance.timeOrigin + performance.now())).catch(() => {});
        }));
      }
      document.addEventListener('visibilitychange', report);
      report();
      </script>`);
  } else res.writeHead(204).end();
});
await new Promise(done => server.listen(0, '127.0.0.1', done));
let app, browser, ui;
async function waitFor(check, label) {
  const deadline = Date.now() + 20000;
  while (Date.now() < deadline) {
    const result = await check();
    if (result) return result;
    if (app?.exitCode != null) throw Error(`Rove exited (${app.exitCode}): ${label}`);
    await new Promise(done => setTimeout(done, 10));
  }
  throw Error(`Timed out: ${label}`);
}
try {
  const base = 'http://127.0.0.1:' + server.address().port;
  createLegacyNativeProfile(profile, { devtoolsMcp: false, askBeforeQuit: false, searchSuggestions: false, sleepTabs: false });
  const db = new DatabaseSync(join(profile, 'era.sqlite'));
  try {
    const state = JSON.parse(db.prepare('SELECT json FROM session WHERE id=1').get().json);
    state.favorites = [];
    state.tabs = Array.from({ length: count }, (_, i) => ({
      id: `tab-${i}`, spaceId: 'personal', title: `Fixture ${i}`, url: `${base}/page/${i}`, pinned: false,
    }));
    state.activeTab = 'tab-0';
    db.prepare('UPDATE session SET json=? WHERE id=1').run(JSON.stringify(state));
  } finally { db.close(); }
  app = spawn(executable, [], {
    env: { ...process.env, ERA_DATA_DIR: profile, ERA_DEBUG_PORT: String(port) },
    windowsHide: true, stdio: ['ignore', 'ignore', 'inherit'],
  });
  await waitFor(async () => {
    try {
      const pages = await fetch(`http://127.0.0.1:${port}/json/list`, { signal: AbortSignal.timeout(500) }).then(r => r.json());
      return pages.some(p => p.url === 'https://era.ui/index.html');
    } catch { return false; }
  }, 'shell debugger');
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  ui = await waitFor(() => browser.contexts().flatMap(c => c.pages()).find(p => p.url() === 'https://era.ui/index.html'), 'shell');
  await ui.locator('.sidebar').waitFor();
  await waitFor(() => seen.get(0), 'initial page frame');
  await ui.evaluate(() => {
    const receive = window.__ERA_RECEIVE__;
    window.__ERA_RECEIVE__ = event => {
      receive(event);
      if (event.type === 'state') window.__frameActivation?.onState(event.state.activeTab);
    };
    let previous;
    let eligible = false;
    window.__frameActivation = {
      onState: () => {},
      missed: 0,
      start() { this.missed = 0; eligible = true; },
      stop() { eligible = false; },
    };
    const frame = now => {
      if (eligible && previous !== undefined && now - previous > 25) window.__frameActivation.missed++;
      previous = now;
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  async function activate(index, timed) {
    seen.delete(index);
    const id = `tab-${index}`;
    const shell = await ui.evaluate(({ id, timed }) => new Promise((done, reject) => {
      const metric = window.__frameActivation;
      let stateAt;
      const timer = setTimeout(() => { metric.stop(); reject(Error(`Activation timed out: ${id}`)); }, 10000);
      metric.onState = active => {
        if (active !== id || stateAt !== undefined) return;
        stateAt = performance.now();
        requestAnimationFrame(() => requestAnimationFrame(() => {
          clearTimeout(timer);
          metric.stop();
          done({ startedEpoch, stateMs: stateAt - start, sidebarFrameMs: performance.now() - start, longSidebarFrames: timed ? metric.missed : 0 });
        }));
      };
      const start = performance.now();
      const startedEpoch = performance.timeOrigin + start;
      if (timed) metric.start();
      window.ipc.postMessage(JSON.stringify({ type: 'activate', id }));
    }), { id, timed });
    const sample = await waitFor(() => {
      const stamp = seen.get(index);
      if (stamp?.shown >= shell.startedEpoch) return stamp;
    }, `visible WebView2 frame of ${id}`);
    return { index, ...shell, pageShownMs: sample.shown - shell.startedEpoch, pageFrameMs: sample.frame - shell.startedEpoch };
  }
  for (let i = 1; i < count; i++) {
    await activate(i, false);
    if (i % 20 === 0) console.log(`Warmed ${i + 1}/${count} actual pages`);
  }
  const samples = [];
  for (let i = 0; i < rounds; i++) samples.push(await activate(i % count, true));
  assert.equal(loads.size, count, 'all pages loaded');
  assert([...loads.values()].every(n => n === 1), 'warm switches must not reload any page');
  const exited = once(app, 'exit');
  await ui.evaluate(() => window.ipc.postMessage(JSON.stringify({ type: 'window', action: 'close' })));
  await Promise.race([exited, new Promise((_, reject) => setTimeout(() => reject(Error('Graceful quit timed out')), 10000).unref())]);
  const saved = new DatabaseSync(join(profile, 'era.sqlite'), { readOnly: true });
  try {
    assert.equal(JSON.parse(saved.prepare('SELECT json FROM session WHERE id=1').get().json).activeTab, `tab-${(rounds - 1) % count}`);
  } finally { saved.close(); }
  const metric = name => {
    const sorted = samples.map(sample => sample[name]).sort((a, b) => a - b);
    const p = k => Number(sorted[Math.ceil(k * sorted.length) - 1].toFixed(1));
    return { median: p(0.5), p95: p(0.95) };
  };
  const result = {
    executable, count, rounds,
    stateMs: metric('stateMs'), sidebarFrameMs: metric('sidebarFrameMs'),
    pageShownMs: metric('pageShownMs'), pageFrameMs: metric('pageFrameMs'),
    longSidebarFrames: samples.reduce((total, s) => total + s.longSidebarFrames, 0),
    noReload: true, finalTabPersisted: true,
  };
  await writeFile(join(output, 'result.json'), JSON.stringify({ ...result, samples }, null, 2));
  console.log(JSON.stringify(result, null, 2));
} finally {
  if (app?.exitCode === null) app.kill();
  await browser?.close().catch(() => {});
  server.closeAllConnections();
  server.close();
}

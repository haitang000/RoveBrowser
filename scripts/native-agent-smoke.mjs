// Run Agent actions through the local protocol. Debug CDP drives the user fixture.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { once } from 'node:events';
import { mkdtemp } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createServer as createTcpServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from '@playwright/test';
import { createLegacyNativeProfile } from './native-profile-fixture.mjs';
import { requestAgent } from './rove-agent.mjs';

const profile = await mkdtemp(join(tmpdir(), 'rove-native-agent-'));
createLegacyNativeProfile(profile);
const db = new DatabaseSync(join(profile, 'era.sqlite'));
const state = JSON.parse(db.prepare('SELECT json FROM session WHERE id=1').get().json);
state.favorites = [];
state.tabs = state.tabs.filter(tab => tab.id === 'start');
state.settings = { ...state.settings, askBeforeQuit: false, searchSuggestions: false };
db.prepare('UPDATE session SET json=? WHERE id=1').run(JSON.stringify(state));
db.close();

const hits = new Map();
let slowResponse;
let controlsLoads = 0;
const server = createServer((req, res) => {
  hits.set(req.url, req.headers.cookie ?? '');
  if (req.url === '/favicon.ico') { res.writeHead(204).end(); return; }
  if (req.url === '/redirect') { res.writeHead(302, { Location: '/landed' }).end(); return; }
  if (req.url === '/failed') { res.destroy(); return; }
  if (req.url === '/user') res.setHeader('Set-Cookie', 'user_session=private; Path=/');
  if (req.url === '/agent') res.setHeader('Set-Cookie', 'agent_session=separate; Path=/');
  res.setHeader('Content-Type', 'text/html; charset=utf-8');
  if (req.url === '/slow') { slowResponse = res; return; }
  if (req.url === '/controls/input') {
    res.end(`<!doctype html><title>Input fixture</title>
      <form action="/controls/input/submitted">
        <input aria-label="Key target" id="keys" name="q"><span id="key-result"></span><span id="typed"></span>
      </form>
      <div role="button" aria-label="Pointer pad" id="pad" style="width:280px;height:80px;background:#777"></div>
      <p id="pointer-log"></p>
      <iframe title="Same frame" src="/controls/input/same"></iframe>
      <iframe title="Cross frame" src="http://localhost:${server.address().port}/controls/input/cross"></iframe>
      <script>
        const keys = document.querySelector('#keys');
        keys.onkeyup = event => document.querySelector('#key-result').textContent = 'Key: ' + event.key + ' ' + event.isTrusted;
        keys.oninput = () => document.querySelector('#typed').textContent = 'Typed: ' + keys.value;
        const pad = document.querySelector('#pad');
        const log = document.querySelector('#pointer-log');
        function record(label, event) {
          const value = label + ': ' + event.isTrusted;
          if (!log.textContent.includes(value)) log.textContent += value + ' ';
        }
        pad.onpointermove = event => record(event.buttons ? 'Drag' : 'Move', event);
        pad.onclick = event => record('Click', event);
        pad.ondblclick = event => record('Double', event);
        pad.addEventListener('wheel', event => { record('Wheel', event); event.preventDefault(); }, { passive: false });
      </script>`);
    return;
  }
  if (req.url === '/controls/input/same') {
    res.end('<!doctype html><title>Same fixture</title><h1>Same origin frame</h1>');
    return;
  }
  if (req.url === '/controls/input/cross') {
    res.end(`<!doctype html><title>Cross fixture</title>
      <input aria-label="Frame input" id="target"><p id="result"></p><p id="pressed"></p>
      <a href="/controls/input/next">Leave the frame</a>
      <iframe title="Nested frame" srcdoc="<h1>Nested child frame</h1>"></iframe>
      <iframe title="Nested cross frame" src="http://127.0.0.1:${server.address().port}/controls/input/deep"></iframe>
      <script>
        const target = document.querySelector('#target');
        target.oninput = () => document.querySelector('#result').textContent = 'Frame typed: ' + target.value;
        target.onpointerdown = event => document.querySelector('#pressed').textContent = 'Frame pointer: ' + event.isTrusted;
      </script>`);
    return;
  }
  if (req.url === '/controls/input/deep') {
    res.end('<!doctype html><title>Deep fixture</title><h1>Nested cross origin frame</h1>');
    return;
  }
  if (req.url === '/controls/pagination') {
    res.end(`<!doctype html><title>Snapshot pagination</title>
      <span id="primary">Label</span><span id="secondary">  reference </span>
      <button aria-labelledby="primary missing secondary" aria-label="Ignored">Fallback</button>
      <button aria-label=" ">Visible <span>fallback</span></button>
      ${Array.from({ length: 98 }, (_, index) => `<button aria-label="Entry ${index + 3}">Button</button>`).join('')}
      <input type="password"><div role="heading">Unsupported role</div>
      <div aria-hidden="true"><button>Hidden by ancestor</button></div>
      <button disabled>Disabled</button><button hidden>Hidden</button>
      <button id="last" aria-label="Last entry">Final button</button><p id="result"></p>
      <script>document.querySelector('#last').onclick = () => {
        document.querySelector('#result').textContent = 'Clicked the last entry';
      };</script>`);
    return;
  }
  if (req.url === '/controls') {
    res.setHeader('Cache-Control', 'no-store');
    const revision = ++controlsLoads;
    res.end(`<!doctype html><title>Controls ${revision}</title>
      <h1>Fixture load ${revision}</h1>
      <label for="choice">Choose a value</label>
      <select id="choice">
        <option value="first">Duplicate label</option>
        <option value="second">Duplicate label</option>
        <optgroup label="Disabled group" disabled><option value="disabled">Disabled option</option></optgroup>
      </select>
      <label for="multiple">Multiple choice</label>
      <select id="multiple" multiple><option>Alpha</option><option>Beta</option><option>Gamma</option>
        ${Array.from({ length: 100 }, (_, index) => `<option>Extra ${index + 1}</option>`).join('')}
      </select>
      <div id="editor" contenteditable aria-label="Write notes"><strong>Original text</strong></div>
      <button id="replace">Replace option</button>
      <p id="result"></p><p id="many"></p><p id="typed"></p>
      <div style="height:2600px"></div><a href="/controls/next">Open next page</a>
      <script>
        const choice = document.querySelector('#choice');
        const multiple = document.querySelector('#multiple');
        const editor = document.querySelector('#editor');
        document.querySelector('#replace').onclick = () => choice.options[1].replaceWith(choice.options[1].cloneNode(true));
        choice.onchange = () => document.querySelector('#result').textContent = 'Value: ' + choice.value;
        multiple.onchange = () => document.querySelector('#many').textContent =
          'Multiple: [' + [...multiple.selectedOptions].map(option => option.label).join(',') + ']';
        editor.oninput = () => document.querySelector('#typed').textContent = 'Edit: [' + editor.textContent + ']';
      </script>`);
    return;
  }
  res.end(`<!doctype html><title>${req.url}</title><input id="typing">${req.url === '/agent' ? '<script>alert("hidden"); window.open("/popup");</script>' : ''}`);
});
await new Promise(done => server.listen(0, '127.0.0.1', done));
const base = `http://127.0.0.1:${server.address().port}`;
const reserve = createTcpServer();
await new Promise(done => reserve.listen(0, '127.0.0.1', done));
const port = reserve.address().port;
await new Promise(done => reserve.close(done));
const token = randomBytes(32).toString('hex');
const debug = Number(process.env.ERA_SMOKE_PORT || 19860);
const call = command => requestAgent(command, { port, token });
const run = async command => {
  const response = await call(command);
  assert.equal(response.status, 'ok', JSON.stringify(response));
  return response.result;
};
const list = async () => (await run({ op: 'list' })).tabs;
const failure = async (command, code) => assert.deepEqual(await call(command), { status: 'error', code });

async function waitFor(fn, description, retryErrors = false) {
  const deadline = Date.now() + 15_000;
  let lastError;
  while (Date.now() < deadline) {
    try {
      const result = await fn();
      if (result) return result;
    } catch (error) {
      if (!retryErrors) throw error;
      lastError = error;
    }
    await delay(80);
  }
  throw new Error(`Timed out: ${description}`, { cause: lastError });
}

let child, uiBrowser, pageBrowser, disabledBrowser;
const exe = resolve(process.env.ERA_SMOKE_EXE || 'native/target/debug/rove.exe');
try {
  child = spawn(exe, [], {
    env: {
      ...process.env, ERA_DATA_DIR: profile, ERA_DEBUG_PORT: String(debug),
      ROVE_AGENT_PORT: String(port), ROVE_AGENT_TOKEN: token,
      ROVE_AGENT_BROWSER_TABS: '1', ROVE_AGENT_PAGE_ACTIONS: '1',
    },
    windowsHide: true, stdio: ['ignore', 'ignore', 'inherit'],
  });
  const exited = once(child, 'exit');
  const connect = port => chromium.connectOverCDP(`http://127.0.0.1:${port}`, { timeout: 1500 });
  uiBrowser = await waitFor(() => connect(debug), 'UI debugger', true);
  const pages = browser => browser.contexts().flatMap(context => context.pages());
  const ui = await waitFor(() => pages(uiBrowser).find(page => page.url() === 'https://era.ui/index.html'), 'UI');
  await ui.waitForSelector('.sidebar', { timeout: 10_000 });
  const send = command => ui.evaluate(command => window.ipc.postMessage(JSON.stringify(command)), command);
  await ui.evaluate(() => {
    window.__agentSmokeState = window.__ERA_INITIAL_STATE__;
    const receive = window.__ERA_RECEIVE__;
    window.__ERA_RECEIVE__ = event => {
      if (event.type === 'state') window.__agentSmokeState = event.state;
      receive(event);
    };
  });
  await send({ type: 'navigate', url: base + '/user' });
  pageBrowser = await waitFor(() => connect(debug + 1), 'user page debugger', true);
  const web = await waitFor(() => pages(pageBrowser).find(page => page.url() === base + '/user'), 'user page');
  const input = web.locator('#typing');
  await input.fill('before');
  assert.equal(await web.evaluate(() => document.cookie), 'user_session=private');
  assert.deepEqual(await list(), []);
  assert.deepEqual(await requestAgent({ op: 'list' }, { port, token: randomBytes(32).toString('hex') }), { status: 'error', code: 'unauthorized' });
  await failure({ op: 'eval', script: '1' }, 'invalid_request');
  await failure({ op: 'open', url: 'file:///C:/secret' }, 'invalid_url');
  await failure({ op: 'navigate', id: 'start', url: base + '/agent' }, 'tab_not_found');
  await failure({ op: 'close', id: 'start' }, 'tab_not_found');

  const { id } = await run({ op: 'open', url: base + '/agent' });
  const ready = pathname => waitFor(async () => (await list()).find(tab => tab.id === id && tab.load === 'ready' && tab.url === base + pathname), pathname);
  assert.equal((await ready('/agent')).title, '/agent');
  assert.equal(hits.get('/agent'), '');
  assert.equal(hits.has('/popup'), false);

  await run({ op: 'navigate', id, url: base + '/slow' });
  await waitFor(() => slowResponse, 'pending Agent navigation');
  assert.deepEqual(await list(), [{ id, load: 'loading', url: null, title: null }]);
  assert.equal(await input.evaluate(element => element === document.activeElement), true);
  await web.keyboard.type(' while loading');
  assert.equal(await input.inputValue(), 'before while loading');
  slowResponse.end('<!doctype html><title>Slow Agent page</title>');
  assert.equal((await ready('/slow')).title, 'Slow Agent page');
  await run({ op: 'navigate', id, url: base + '/redirect' });
  assert.equal((await ready('/landed')).title, '/landed');
  assert.equal(hits.get('/landed'), 'agent_session=separate');
  await run({ op: 'navigate', id, url: base + '/landed#hash' });
  assert.equal((await ready('/landed#hash')).title, '/landed');
  await run({ op: 'navigate', id, url: base + '/landed#hash' });
  await ready('/landed#hash');
  await run({ op: 'navigate', id, url: base + '/failed' });
  assert.deepEqual(await waitFor(async () => (await list()).find(tab => tab.load === 'failed'), 'failed navigation'),
    { id, load: 'failed', url: null, title: null });
  await run({ op: 'navigate', id, url: base + '/landed' });
  await ready('/landed');
  assert.equal(await web.evaluate(() => document.cookie), 'user_session=private');
  assert.deepEqual(pages(pageBrowser).map(page => page.url()), [base + '/user']);
  const foreground = await ui.evaluate(() => ({ active: window.__agentSmokeState.activeTab, tabs: window.__agentSmokeState.tabs.map(tab => tab.id) }));
  assert.deepEqual(foreground, { active: 'start', tabs: ['start'] });
  await run({ op: 'close', id });
  await failure({ op: 'close', id }, 'tab_not_found');
  assert.deepEqual(await list(), []);
  assert.equal(await input.inputValue(), 'before while loading');

  const { id: controlTab } = await run({ op: 'browser_open', url: base + '/controls' });
  const page = (op, fields = {}) => run({ op, id: controlTab, ...fields });
  const snapshotAt = path => waitFor(async () => {
    const response = await call({ op: 'page_snapshot', id: controlTab });
    return response.status === 'ok' && response.result.url === base + path && response.result;
  }, path);
  const initial = await snapshotAt('/controls');
  const element = label => {
    const entry = initial.elements.find(element => element.label === label);
    assert.ok(entry, label);
    return { snapshot: initial.snapshot, element: entry.element };
  };
  const single = element('Choose a value');
  const multiple = element('Multiple choice');
  assert.equal((await page('page_scroll', { dx: 0, dy: 600 })).scroll.y, 600);
  assert.equal((await page('page_scroll', { dx: 0, dy: -600 })).scroll.y, 0);
  await failure({ op: 'page_scroll', id: controlTab, dx: 0, dy: 16001 }, 'invalid_scroll');
  await failure({ op: 'browser_forward', id: controlTab }, 'history_unavailable');
  const listed = await page('page_options', single);
  assert.deepEqual(listed.options.map(option => [option.label, option.selected, option.disabled]), [
    ['Duplicate label', true, false], ['Duplicate label', false, false], ['Disabled option', false, true],
  ]);
  await failure({ op: 'page_select', id: controlTab, ...single, options: [3] }, 'invalid_options');
  await page('page_click', element('Replace option'));
  await failure({ op: 'page_select', id: controlTab, ...single, options: [2] }, 'stale_option');
  await page('page_options', single);
  assert.deepEqual(await page('page_select', { ...single, options: [2] }), { applied: true, changed: true });
  const firstOptions = await page('page_options', multiple);
  assert.equal(firstOptions.multiple, true);
  assert.equal(firstOptions.nextOffset, 100);
  const moreOptions = await page('page_options', { ...multiple, offset: firstOptions.nextOffset });
  assert.equal(moreOptions.nextOffset, null);
  assert.equal(moreOptions.options.at(-1).label, 'Extra 100');
  await page('page_select', { ...multiple, options: [1, 103] });
  await page('page_fill', { ...element('Write notes'), text: 'Editable text' });
  const filled = await snapshotAt('/controls');
  assert.match(filled.text, /Value: second/);
  assert.match(filled.text, /Multiple: \[Alpha,Extra 100\]/);
  assert.match(filled.text, /Edit: \[Editable text\]/);

  await page('page_options', { ...multiple, snapshot: filled.snapshot });
  await page('page_select', { ...multiple, snapshot: filled.snapshot, options: [] });
  await page('page_fill', { ...element('Write notes'), snapshot: filled.snapshot, text: '' });
  const cleared = await snapshotAt('/controls');
  assert.match(cleared.text, /Multiple: \[\]/);
  assert.match(cleared.text, /Edit: \[\]/);
  await page('page_click', { ...element('Open next page'), snapshot: cleared.snapshot });
  await snapshotAt('/controls/next');
  // Give WebView2 a history entry created by browser navigation. A synthetic
  // link click can leave the previous entry out of native back navigation.
  await page('browser_navigate', { url: base + '/controls' });
  await snapshotAt('/controls');
  await page('browser_navigate', { url: base + '/controls/next' });
  await snapshotAt('/controls/next');
  await page('browser_back');
  const beforeReload = await snapshotAt('/controls');
  const loaded = controlsLoads;
  await page('browser_reload');
  await waitFor(async () => {
    const { tabs } = await run({ op: 'browser_list' });
    const tab = tabs.find(tab => tab.id === controlTab);
    return controlsLoads > loaded && tab?.title === 'Controls ' + controlsLoads && !tab.loading;
  }, 'controls reload');
  await failure({ op: 'page_click', id: controlTab, ...element('Open next page'), snapshot: beforeReload.snapshot }, 'stale_snapshot');
  await page('browser_forward');
  await snapshotAt('/controls/next');
  await page('browser_navigate', { url: base + '/controls/input' });
  const inputPage = await snapshotAt('/controls/input');
  const keyTarget = inputPage.elements.find(row => row.label === 'Key target');
  await page('page_key', { snapshot: inputPage.snapshot, element: keyTarget.element, key: 'z', modifiers: ['shift'] });
  const pad = inputPage.elements.find(row => row.label === 'Pointer pad').bounds;
  const x = Math.round(pad.x + 10);
  const y = Math.round(pad.y + 10);
  const pointer = (action, fields = {}) => page('page_pointer', {
    snapshot: inputPage.snapshot, event: { action, x, y, ...fields },
  });
  await pointer('move');
  await pointer('click');
  await pointer('double_click');
  await pointer('drag', { to_x: x + 120, to_y: y + 40 });
  await pointer('wheel', { dx: 0, dy: 120 });
  await failure({
    op: 'page_pointer', id: controlTab, snapshot: inputPage.snapshot,
    event: { action: 'move', x: inputPage.scroll.viewportWidth + 1, y },
  }, 'pointer_outside_viewport');
  const inputResult = await snapshotAt('/controls/input');
  assert.match(inputResult.text, /Key: Z true/);
  assert.match(inputResult.text, /Typed: Z/);
  for (const event of ['Move', 'Click', 'Double', 'Drag', 'Wheel']) {
    assert.ok(inputResult.text.includes(event + ': true'), event);
  }

  const frames = await waitFor(async () => {
    const { frames } = await page('page_frames');
    return frames.some(frame => frame.url === 'about:srcdoc')
      && frames.some(frame => frame.url?.endsWith('/controls/input/deep')) && frames;
  }, 'iframe catalog');
  const same = frames.find(frame => frame.url?.endsWith('/controls/input/same'));
  const cross = frames.find(frame => frame.url?.endsWith('/controls/input/cross'));
  const nested = frames.find(frame => frame.url === 'about:srcdoc');
  const deep = frames.find(frame => frame.url?.endsWith('/controls/input/deep'));
  assert.equal(nested.parent, cross.frame);
  assert.equal(deep.parent, cross.frame);
  const framePage = (frame, op, fields) => page(op, { frame, ...fields });
  assert.match((await framePage(same.frame, 'page_snapshot')).text, /Same origin frame/);
  assert.match((await framePage(nested.frame, 'page_snapshot')).text, /Nested child frame/);
  assert.match((await framePage(deep.frame, 'page_snapshot')).text, /Nested cross origin frame/);
  const frameInitial = await framePage(cross.frame, 'page_snapshot');
  const frameInput = frameInitial.elements.find(row => row.label === 'Frame input');
  const frameBounds = inputResult.embeds.find(frame => frame.title === 'Cross frame').bounds;
  await page('page_pointer', {
    snapshot: inputResult.snapshot, event: {
      action: 'click', x: Math.round(frameBounds.x + frameInput.bounds.x + 10),
      y: Math.round(frameBounds.y + frameInput.bounds.y + 10),
    },
  });
  await framePage(cross.frame, 'page_fill', { snapshot: frameInitial.snapshot, element: frameInput.element, text: 'inside' });
  await framePage(cross.frame, 'page_key', { snapshot: frameInitial.snapshot, element: frameInput.element, key: 'End' });
  await framePage(cross.frame, 'page_key', { snapshot: frameInitial.snapshot, element: frameInput.element, key: 'x' });
  const frameResult = await framePage(cross.frame, 'page_snapshot');
  assert.match(frameResult.text, /Frame typed: insidex/);
  assert.match(frameResult.text, /Frame pointer: true/);
  const frameLink = frameResult.elements.find(row => row.label === 'Leave the frame');
  await framePage(cross.frame, 'page_click', { snapshot: frameResult.snapshot, element: frameLink.element });
  await waitFor(async () => {
    const { frames } = await page('page_frames');
    return frames.find(frame => frame.url?.endsWith('/controls/input/next'));
  }, 'iframe navigation');
  await failure({ op: 'page_snapshot', id: controlTab, frame: cross.frame }, 'stale_frame');
  const preSubmit = await snapshotAt('/controls/input');
  await page('page_key', { snapshot: preSubmit.snapshot, element: keyTarget.element, key: 'Enter' });
  await snapshotAt('/controls/input/submitted?q=Z');
  await page('browser_close');

  const paginationUrl = base + '/controls/pagination';
  const { id: paginationTab } = await run({ op: 'browser_open', url: paginationUrl });
  const pagination = (op, fields = {}) => run({ op, id: paginationTab, ...fields });
  const first = await waitFor(async () => {
    const response = await call({ op: 'page_snapshot', id: paginationTab });
    return response.status === 'ok' && response.result.url === paginationUrl && response.result;
  }, 'pagination fixture');
  assert.equal(first.elements.length, 100);
  assert.deepEqual(first.elements.slice(0, 3).map(entry => entry.label), ['Label reference', 'Visible fallback', 'Entry 3']);
  assert.equal(first.elements.at(-1).label, 'Entry 100');
  assert.equal(first.nextOffset, 100);
  const last = await pagination('page_snapshot', { offset: first.nextOffset });
  assert.equal(last.nextOffset, null);
  assert.deepEqual(last.elements.map(({ element, label }) => [element, label]), [[1, 'Last entry']]);
  await failure({ op: 'page_click', id: paginationTab, snapshot: first.snapshot, element: 1 }, 'stale_snapshot');
  await pagination('page_click', { snapshot: last.snapshot, element: 1 });
  const pastEnd = await pagination('page_snapshot', { offset: 101 });
  assert.deepEqual(pastEnd.elements, []);
  assert.equal(pastEnd.nextOffset, null);
  assert.match(pastEnd.text, /Clicked the last entry/);
  await pagination('browser_close');

  // Leave tabs open: they must not restore with the user's session.
  for (let i = 0; i < 4; i++) await run({ op: 'open', url: base + '/agent' });
  await failure({ op: 'open', url: base + '/agent' }, 'tab_limit');
  await send({ type: 'window', action: 'close' }).catch(() => {});
  await Promise.race([exited, delay(7_000, null, { ref: false }).then(() => { throw new Error('Rove did not exit'); })]);
  const saved = new DatabaseSync(join(profile, 'era.sqlite'), { readOnly: true });
  try {
    const session = JSON.parse(saved.prepare('SELECT json FROM session WHERE id=1').get().json);
    assert.equal(session.activeTab, 'start');
    assert.deepEqual(session.tabs.map(tab => tab.url), [base + '/user']);
    assert.equal(saved.prepare('SELECT count(*) AS count FROM history WHERE url LIKE ? AND url <> ? AND url NOT LIKE ?')
      .get(base + '/%', base + '/user', base + '/controls%').count, 0);
  } finally { saved.close(); }
  const env = { ...process.env, ERA_DATA_DIR: profile, ERA_DEBUG_PORT: String(debug + 2) };
  delete env.ROVE_AGENT_PORT;
  delete env.ROVE_AGENT_TOKEN;
  child = spawn(exe, [], { env, windowsHide: true, stdio: ['ignore', 'ignore', 'inherit'] });
  const disabledExit = once(child, 'exit');
  disabledBrowser = await waitFor(() => connect(debug + 2), 'disabled UI debugger', true);
  const disabledUi = await waitFor(() => pages(disabledBrowser).find(page => page.url() === 'https://era.ui/index.html'), 'disabled UI');
  await disabledUi.waitForSelector('.sidebar', { timeout: 10_000 });
  await assert.rejects(call({ op: 'list' }), { code: 'ECONNREFUSED' });
  await disabledUi.evaluate(() => window.ipc.postMessage(JSON.stringify({ type: 'window', action: 'close' }))).catch(() => {});
  await Promise.race([disabledExit, delay(7_000, null, { ref: false }).then(() => { throw new Error('Rove did not exit'); })]);
  console.log('Agent tab isolation, controls, keyboard, pointer, and iframe navigation passed.');
} finally {
  if (child?.exitCode === null) child.kill();
  await pageBrowser?.close().catch(() => {});
  await uiBrowser?.close().catch(() => {});
  await disabledBrowser?.close().catch(() => {});
  server.closeAllConnections();
  server.close();
}

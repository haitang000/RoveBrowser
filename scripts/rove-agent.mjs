import { createConnection } from 'node:net';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

export function requestAgent(command, { port = Number(process.env.ROVE_AGENT_PORT), token = process.env.ROVE_AGENT_TOKEN } = {}) {
  if (!Number.isInteger(port) || port < 1024 || port > 65535 || !/^[a-f0-9]{64}$/i.test(token ?? '')) {
    return Promise.reject(new Error('Set ROVE_AGENT_PORT and ROVE_AGENT_TOKEN before connecting.'));
  }
  const payload = JSON.stringify({ token, command }) + '\n';
  return new Promise((resolve, reject) => {
    const socket = createConnection({ host: '127.0.0.1', port });
    const timer = setTimeout(() => socket.destroy(new Error('Rove Agent did not respond in time.')), 15_000);
    const chunks = [];
    let size = 0;
    socket.once('connect', () => socket.write(payload));
    socket.once('error', reject);
    socket.once('close', () => {
      clearTimeout(timer);
      reject(new Error('Rove Agent closed the connection without a response.'));
    });
    socket.on('data', chunk => {
      const end = chunk.indexOf(10);
      const part = end < 0 ? chunk : chunk.subarray(0, end);
      size += part.length;
      if (size > 256 * 1024) {
        socket.destroy(new Error('Rove Agent response is too large.'));
        return;
      }
      chunks.push(part);
      if (end < 0) return;
      try { resolve(JSON.parse(Buffer.concat(chunks).toString('utf8'))); }
      catch { reject(new Error('Rove Agent sent an invalid response.')); }
      socket.destroy();
    });
  });
}

function unsigned(raw, max = 0xffffffff) {
  const value = Number(raw);
  return /^\d+$/.test(raw) && Number.isSafeInteger(value) && value <= max ? value : null;
}

function scrollDelta(raw) {
  const value = Number(raw);
  return /^-?\d+$/.test(raw) && Number.isInteger(value) && Math.abs(value) <= 16000 ? value : null;
}

function pointerEvent(action, args) {
  const [x, y] = args.slice(0, 2).map(value => unsigned(value));
  if (x == null || y == null) return;
  if (action === 'move' && args.length === 2) return { action, x, y };
  if (action === 'click' && (args.length === 2 || args.length === 3)) {
    const button = args[2] ?? 'left';
    if (['left', 'middle', 'right'].includes(button)) return { action, x, y, button };
  }
  if (action === 'double-click' && args.length === 2) return { action: 'double_click', x, y };
  if (action === 'drag' && args.length === 4) {
    const [to_x, to_y] = args.slice(2).map(value => unsigned(value));
    if (to_x !== null && to_y !== null) return { action, x, y, to_x, to_y };
  }
  if (action === 'wheel' && args.length === 4) {
    const [dx, dy] = args.slice(2).map(scrollDelta);
    if (dx !== null && dy !== null) return { action, x, y, dx, dy };
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const [op, ...input] = process.argv.slice(2);
  const withFrame = input[0] === '--frame';
  const args = withFrame ? input.slice(2) : input;
  let command;
  if (op === 'list' && args.length === 0) command = { op };
  if (op === 'open' && args.length === 1) command = { op, url: args[0] };
  if (op === 'navigate' && args.length === 2) command = { op, id: args[0], url: args[1] };
  if (op === 'close' && args.length === 1) command = { op, id: args[0] };
  if (op === 'browser-list' && args.length <= 1) {
    const offset = unsigned(args[0] ?? '0', Number.MAX_SAFE_INTEGER);
    if (offset !== null) command = { op: 'browser_list', offset };
  }
  if (op === 'browser-open' && args.length === 1) command = { op: 'browser_open', url: args[0] };
  if (op === 'browser-navigate' && args.length === 2) command = { op: 'browser_navigate', id: args[0], url: args[1] };
  if (op === 'browser-activate' && args.length === 1) command = { op: 'browser_activate', id: args[0] };
  if (op === 'browser-close' && args.length === 1) command = { op: 'browser_close', id: args[0] };
  if (['browser-back', 'browser-forward', 'browser-reload'].includes(op) && args.length === 1) {
    command = { op: op.replace('-', '_'), id: args[0] };
  }
  if (op === 'page-frames' && args.length === 1) command = { op: 'page_frames', id: args[0] };
  if (op === 'page-snapshot' && (args.length === 1 || args.length === 2)) {
    const offset = unsigned(args[1] ?? '0');
    if (offset !== null) command = { op: 'page_snapshot', id: args[0], offset };
  }
  if (op === 'page-click' && args.length === 3) {
    const element = unsigned(args[2]);
    if (element) command = { op: 'page_click', id: args[0], snapshot: args[1], element };
  }
  if (op === 'page-fill' && args.length === 4) {
    const element = unsigned(args[2]);
    if (element) command = { op: 'page_fill', id: args[0], snapshot: args[1], element, text: args[3] };
  }
  if (op === 'page-scroll' && args.length === 3) {
    const [dx, dy] = args.slice(1).map(scrollDelta);
    if (dx !== null && dy !== null) command = { op: 'page_scroll', id: args[0], dx, dy };
  }
  if (op === 'page-options' && (args.length === 3 || args.length === 4)) {
    const element = unsigned(args[2]);
    const offset = unsigned(args[3] ?? '0');
    if (element && offset !== null) command = { op: 'page_options', id: args[0], snapshot: args[1], element, offset };
  }
  if (op === 'page-select' && args.length >= 3) {
    const element = unsigned(args[2]);
    const options = args.slice(3).map(value => unsigned(value));
    if (element && options.every(Boolean)) command = { op: 'page_select', id: args[0], snapshot: args[1], element, options };
  }
  if (op === 'page-key' && args.length >= 3) {
    const [id, snapshot, key, ...rest] = args;
    const hasElement = /^\d+$/.test(rest[0] ?? '');
    const element = hasElement ? unsigned(rest[0]) : null;
    const modifiers = hasElement ? rest.slice(1) : rest;
    if ((!hasElement || element) && modifiers.every(value => ['alt', 'ctrl', 'meta', 'shift'].includes(value))) {
      command = { op: 'page_key', id, snapshot, key, element, modifiers };
    }
  }
  if (op === 'page-pointer' && args.length >= 5) {
    const event = pointerEvent(args[2], args.slice(3));
    if (event) command = { op: 'page_pointer', id: args[0], snapshot: args[1], event };
  }
  if (withFrame) {
    const frameOps = ['page-snapshot', 'page-click', 'page-fill', 'page-scroll', 'page-options', 'page-select', 'page-key'];
    if (command && input[1] && frameOps.includes(op)) command.frame = input[1];
    else command = undefined;
  }
  if (!command) {
    console.error([
      'Usage: node scripts/rove-agent.mjs <command>',
      '  list | open <url> | navigate <id> <url> | close <id>',
      '  browser-list [offset] | browser-open <url> | browser-navigate <id> <url>',
      '  browser-activate <id> | browser-close <id>',
      '  browser-back <id> | browser-forward <id> | browser-reload <id>',
      '  page-snapshot <id> [offset]',
      '  page-click <id> <snapshot> <element> | page-fill <id> <snapshot> <element> <text>',
      '  page-scroll <id> <dx> <dy>',
      '  page-options <id> <snapshot> <element> [offset]',
      '  page-select <id> <snapshot> <element> [option...]',
      '  page-frames <id>',
      '  page-key <id> <snapshot> <key> [element] [alt|ctrl|meta|shift...]',
      '  page-pointer <id> <snapshot> <move|click|double-click|drag|wheel> <x> <y> [button|to-x to-y|dx dy]',
      '  Use --frame <frame> before the tab id for snapshot, click, fill, scroll, options, select or key.',
    ].join('\n'));
    process.exitCode = 1;
  } else {
    try {
      const response = await requestAgent(command);
      console.log(JSON.stringify(response));
      if (response.status !== 'ok') process.exitCode = 1;
    } catch (error) {
      console.error(error.message);
      process.exitCode = 1;
    }
  }
}

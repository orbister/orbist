/* A tiny DevTools client, so the checks need only Node 22+ and an installed Chromium. */
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const find = () => [process.env.CHROMIUM, '/usr/bin/chromium', '/usr/bin/chromium-browser', '/usr/bin/google-chrome', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'].find(p => p && existsSync(p));

export async function launch() {
  const bin = find(); if (!bin) throw new Error('No Chromium found. Set CHROMIUM=/path/to/chromium');
  const dir = mkdtempSync(join(tmpdir(), 'design-check-'));
  const proc = spawn(bin, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${dir}`, '--no-first-run', '--disable-gpu', '--hide-scrollbars', '--force-color-profile=srgb', '--disable-background-networking', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  const url = await new Promise((ok, bad) => { let s = ''; proc.stderr.on('data', d => { s += d; const m = s.match(/ws:\/\/\S+/); if (m) ok(m[0]); }); proc.on('exit', c => bad(new Error('Chromium exited ' + c + '\n' + s))); });
  const ws = new WebSocket(url); await new Promise(r => (ws.onopen = r)); let n = 0; const wait = new Map(); const hear = [];
  ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id) { const w = wait.get(m.id); wait.delete(m.id); m.error ? w[1](new Error(m.error.message)) : w[0](m.result); } else hear.forEach(f => f(m)); };
  const send = (method, params = {}, sessionId) => new Promise((ok, bad) => { const id = ++n; wait.set(id, [ok, bad]); ws.send(JSON.stringify({ id, method, params, sessionId })); });
  const page = async (width = 1440, height = 900) => {
    const { targetId } = await send('Target.createTarget', { url: 'about:blank' }); const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true }); const s = (m, p) => send(m, p, sessionId); const errors = [];
    hear.push(m => { if (m.sessionId !== sessionId) return; if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text); if (m.method === 'Log.entryAdded' && m.params.entry.level === 'error') errors.push(m.params.entry.text + ' ' + (m.params.entry.url || '')); if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push(m.params.args.map(a => a.value || a.description).join(' ')); if (m.method === 'Network.requestWillBeSent' && /^https?:/.test(m.params.request.url)) errors.push('Network request: ' + m.params.request.url); });
    await s('Page.enable'); await s('Runtime.enable'); await s('Log.enable'); await s('Network.enable');
    const P = { errors, size: (w, h) => s('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: false }),
      goto: async u => { const done = new Promise(r => { const f = m => { if (m.sessionId === sessionId && m.method === 'Page.loadEventFired') { hear.splice(hear.indexOf(f), 1); r(); } }; hear.push(f); }); await s('Page.navigate', { url: u }); await done; await P.run('document.fonts.ready.then(()=>1)'); },
      run: async (e) => { const r = await s('Runtime.evaluate', { expression: e, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; },
      key: async (combo) => { const m = combo.split('+'); const k = m.pop(); const mod = (m.includes('Alt') ? 1 : 0) | (m.includes('Ctrl') ? 2 : 0) | (m.includes('Shift') ? 8 : 0); const code = { Enter: 13, Escape: 27, Tab: 9, ArrowDown: 40, ArrowUp: 38, ArrowLeft: 37, ArrowRight: 39, ' ': 32, Home: 36, End: 35 }[k] || k.toUpperCase().charCodeAt(0); const text = k === 'Enter' ? '\r' : k.length === 1 && !(mod & 3) ? k : undefined; await s('Input.dispatchKeyEvent', { type: text ? 'keyDown' : 'rawKeyDown', key: k, windowsVirtualKeyCode: code, modifiers: mod, text }); await s('Input.dispatchKeyEvent', { type: 'keyUp', key: k, windowsVirtualKeyCode: code, modifiers: mod }); },
      type: t => s('Input.insertText', { text: t }), click: async (x, y) => { for (const type of ['mousePressed', 'mouseReleased']) await s('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 }); },
      shot: async (o = {}) => Buffer.from((await s('Page.captureScreenshot', { format: o.format || 'png', quality: o.quality, captureBeyondViewport: false })).data, 'base64') };
    await P.size(width, height); return P;
  };
  return { page, close: async () => { try { await send('Browser.close'); } catch {} proc.kill(); rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); } };
}

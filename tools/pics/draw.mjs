// bank.html 의 화면들을 jpg로 그린다. node tools/pics/draw.mjs
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
const here = import.meta.dirname, tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pc-draw-')), port = 9333;
const chrome = ['C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'].find((p) => fs.existsSync(p));
const k = spawn(chrome, ['--headless=new', '--disable-gpu', '--no-first-run', `--user-data-dir=${tmp}`, `--remote-debugging-port=${port}`, 'about:blank'], { stdio: 'ignore' });
let t;
for (let i = 0; i < 80 && !t; i++) { await new Promise((r) => setTimeout(r, 100)); t = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json()).then((l) => l.find((x) => x.type === 'page')).catch(() => null); }
const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
let n = 0; const wait = new Map(); ws.onmessage = (e) => { const m = JSON.parse(e.data); wait.get(m.id)?.(m.result); };
const cdp = (method, params = {}) => new Promise((r) => { wait.set(++n, r); ws.send(JSON.stringify({ id: n, method, params })); });
await cdp('Emulation.setDeviceMetricsOverride', { width: 360, height: 772, deviceScaleFactor: 3, mobile: true });
for (const p of ['home', 'send', 'all', 'pin', 'coins', 'coins2', 'visit', 'got']) {
  await cdp('Page.navigate', { url: 'about:blank' }); await cdp('Page.navigate', { url: `${pathToFileURL(path.join(here, 'bank.html'))}#${p}` });
  await new Promise((r) => setTimeout(r, 500));
  const { data } = await cdp('Page.captureScreenshot', { format: 'jpeg', quality: 82 });
  fs.writeFileSync(path.join(here, p + '.jpg'), Buffer.from(data, 'base64')); console.log(p);
}
await cdp('Browser.close'); await new Promise((r) => (k.exitCode === null ? k.on('exit', r) : r()));
fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });

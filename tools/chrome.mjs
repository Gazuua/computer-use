// 시험용 엔진 · 크롬 한 벌: 임시 프로필에 확장을 올리고 시험용 파이프로 잇는다. 쓰던 크롬과 설치된 엔진은 건드리지 않는다.
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const root = path.resolve(import.meta.dirname, '..'), bin = path.join(root, 'engine/target/release');
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** `own`이면 중계 설정과 앱 파일도 임시 폴더에서 읽는다 */
export async function start({ tag = 'test', own = false } = {}) {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pc-chrome-')), HOST = `io.github.gazuua.pc_${tag}`;
  // 추가 기능은 사본으로 시험한다
  const env = { ...process.env, PC_PIPE: `\\\\.\\pipe\\pc-engine-chrome-${tag}`, PC_COMMANDS: path.join(tmp, 'commands'), PC_SAVED: path.join(tmp, 'saved'), PC_EXE: path.join(bin, 'pc.exe') };
  if (own) env.LOCALAPPDATA = path.join(tmp, 'local');
  fs.cpSync(path.join(root, 'commands'), env.PC_COMMANDS, { recursive: true });
  const reg = `HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\${HOST}`, kids = [];

  for (const f of ['sw.js', 'page.js']) {
    const r = spawnSync(process.execPath, ['--check', path.join(root, 'extension', f)], { encoding: 'utf8' });
    if (r.status) throw new Error(r.stderr);
  }
  // 확장 사본: 부르는 이름만 시험용으로
  const ext = path.join(tmp, 'ext');
  fs.cpSync(path.join(root, 'extension'), ext, { recursive: true });
  const sw = path.join(ext, 'sw.js');
  fs.writeFileSync(sw, fs.readFileSync(sw, 'utf8').replace("'io.github.gazuua.pc'", `'${HOST}'`));
  const id = fs.readFileSync(path.join(root, 'engine/src/bin/engine.rs'), 'utf8').match(/EXTENSION: &str = "(\w+)"/)[1];
  const about = path.join(tmp, 'host.json');
  fs.writeFileSync(about, JSON.stringify({ name: HOST, description: 'test', path: path.join(bin, 'pc-bridge.exe'), type: 'stdio', allowed_origins: [`chrome-extension://${id}/`] }));
  spawnSync('reg', ['add', reg, '/ve', '/t', 'REG_SZ', '/f', '/d', about]);
  fs.writeFileSync(path.join(tmp, 'policy.toml'), 'stop_on_mouse = false\nask_window = false\n');

  kids.push(spawn(path.join(bin, 'pc-engine.exe'), ['--pipe', env.PC_PIPE, '--log', path.join(tmp, 'log'), '--policy', path.join(tmp, 'policy.toml'), '--phone-file', path.join(tmp, 'phone.json'), '--droid-file', path.join(tmp, 'droid.json')], { env, stdio: 'ignore' }));
  // 관리자 권한이면 크롬이 스스로 다시 켜지며 통로를 잃는다. 이 PC 안의 시험 페이지만 여는 데 쓴다
  const args = ['--headless=new', '--do-not-de-elevate', `--user-data-dir=${path.join(tmp, 'profile')}`, '--no-first-run', '--no-default-browser-check', '--remote-debugging-pipe', '--enable-unsafe-extension-debugging', '--window-size=1280,900', '--lang=ko', 'about:blank'];
  const chrome = spawn('C:/Program Files/Google/Chrome/Application/chrome.exe', args, { env, stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] });
  kids.push(chrome);
  chrome.stdio[3].on('error', () => {}); // 시험이 크롬을 먼저 닫기도 한다
  const waits = new Map();
  let n = 0, rest = '';
  chrome.stdio[4].on('data', (d) => {
    const parts = (rest + d).split('\0');
    rest = parts.pop();
    for (const p of parts) { const m = JSON.parse(p); waits.get(m.id)?.(m); waits.delete(m.id); }
  });
  const cdp = (method, params = {}, sessionId) => new Promise((done, fail) => { waits.set(++n, done); setTimeout(() => fail(new Error(`크롬이 답하지 않음: ${method}`)), 10_000).unref(); chrome.stdio[3].write(JSON.stringify({ id: n, method, params, sessionId }) + '\0'); });

  const stop = async () => {
    await Promise.race([cdp('Browser.close').catch(() => {}), sleep(2000)]);
    for (const k of kids) k.kill();
    await sleep(500);
    spawnSync('reg', ['delete', reg, '/f']);
    try { fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }); } catch { /* 크롬이 아직 쥐고 있으면 둔다 */ }
  };
  const pc = (...a) => new Promise((done) => {
    const p = spawn(path.join(bin, 'pc.exe'), a, { env });
    let o = '';
    p.stdout.on('data', (d) => (o += d)); p.stderr.on('data', (d) => (o += d));
    p.on('close', (code) => done({ code, out: o.trim() }));
  });
  /** 탭 안에서 스크립트 돌리기 (시험 준비용) */
  const evaluate = async (match, expression) => {
    const t = (await cdp('Target.getTargets')).result.targetInfos.find((x) => x.url.includes(match));
    const { sessionId } = (await cdp('Target.attachToTarget', { targetId: t.targetId, flatten: true })).result;
    const r = (await cdp('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, sessionId)).result;
    await cdp('Target.detachFromTarget', { sessionId });
    return r?.result?.value ?? r?.exceptionDetails?.exception?.description;
  };
  try {
    // 개발자 모드가 꺼져 있으면 확장을 다시 읽을 때 꺼진 채로 남는다
    const { targetId } = (await cdp('Target.createTarget', { url: 'chrome://extensions/' })).result;
    for (let i = 0; i < 30 && (await evaluate('chrome://extensions', 'typeof chrome.developerPrivate')) !== 'object'; i++) await sleep(100);
    await evaluate('chrome://extensions', 'chrome.developerPrivate.updateProfileConfiguration({ inDeveloperMode: true })');
    await cdp('Target.closeTarget', { targetId });
    const got = await cdp('Extensions.loadUnpacked', { path: ext });
    if (got.error || got.result.id !== id) throw new Error(got.error?.message || `확장 번호가 다름: ${got.result.id}`);
  } catch (e) { await stop(); throw e; }
  for (let i = 0; i < 100 && !(await pc('status')).out.includes('크롬 연결됨'); i++) await sleep(100);
  const now = (await pc('status')).out;
  if (!now.includes('크롬 연결됨')) { await stop(); throw new Error(`시험용 엔진과 크롬이 이어지지 않음: ${now}`); }
  /** MCP 서버로 켜서 말 걸기 */
  const mcp = () => {
    const p = spawn(path.join(bin, 'pc.exe'), ['mcp'], { env, stdio: ['pipe', 'pipe', 'inherit'] }), want = new Map();
    let k = 0, left = '';
    kids.push(p);
    p.stdout.on('data', (d) => {
      const lines = (left + d).split('\n');
      left = lines.pop();
      for (const l of lines) { const m = JSON.parse(l); want.get(m.id)?.(m); want.delete(m.id); }
    });
    const ask = (method, params) => new Promise((done) => { want.set(++k, done); p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: k, method, params }) + '\n'); });
    return { ask, tool: async (name, args = {}) => (await ask('tools/call', { name, arguments: args })).result, note: (method) => p.stdin.write(JSON.stringify({ jsonrpc: '2.0', method }) + '\n') };
  };
  return { mcp, pc, act: (...steps) => pc('do', JSON.stringify(steps)), stop, tmp, env, cdp, evaluate };
}

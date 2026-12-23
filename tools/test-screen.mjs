// 폰 앱의 원격 화면 시험: 앱(pcApp)과 그림을 흉내 내고 진짜 터치를 보낸다. node tools/test-screen.mjs [그림을 둘 폴더]
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { sleep, start } from './chrome.mjs';

const web = path.resolve(import.meta.dirname, '../phone/app/src/main/assets/web'), out = process.argv[2];
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : `\n${typeof extra === 'string' ? extra : JSON.stringify(extra)}`); };

/** 앱인 척하기. 보낸 입력은 sent, 다음 그림은 paint() 로 */
const fake = () => {
  const card = { code: 'gm4x', until: 0, body: JSON.stringify({ kind: 'hand', code: 'gm4x', what: '네이버 로그인', place: 'chrome · 네이버 : 로그인 · nid.example.com', facts: [], until: 0 }) };
  const state = { link: 'ok', phone: '48201957', key: { digits: '48201957' }, notify: true, battery: true, version: '1.2', code: 1, app: 1, dark: false, scale: 1.15, open: null, hand: card, live: '', recent: [] };
  const f = { sent: [], calls: [], frames: [], wake: null, seq: 0, state, value: null };
  window.fake = f;
  window.pcApp = new Proxy({
    state: () => JSON.stringify(state),
    handSend: (e, id) => { f.sent.push(JSON.parse(e)); if (id) setTimeout(() => pcReply(id, { ok: true, value: f.value }), 5); },
  }, { get: (t, k) => t[k] || ((...a) => { f.calls.push([k, ...a]); }) });
  const real = window.fetch;
  window.fetch = async (u, o) => {
    if (!String(u).startsWith('frame?')) return real(u, o);
    while (!f.frames.length) await new Promise((r) => { f.wake = r; });
    const { head, jpg, status } = f.frames.shift();
    if (status) return new Response('', { status });
    const h = new TextEncoder().encode(JSON.stringify(head)), b = new Uint8Array(2 + h.length + jpg.length);
    new DataView(b.buffer).setUint16(0, h.length);
    b.set(h, 2); b.set(jpg, 2 + h.length);
    return new Response(b);
  };
  f.push = (x) => { f.frames.push(x); f.wake?.(); };
  f.paint = async (head, color, text = '') => {
    const c = Object.assign(document.createElement('canvas'), { width: head.pw || head.w, height: head.ph || head.h }), g = c.getContext('2d');
    g.fillStyle = color; g.fillRect(0, 0, c.width, c.height);
    g.fillStyle = '#222'; g.font = '34px sans-serif'; g.fillText(text, 30, 80);
    const jpg = new Uint8Array(await (await new Promise((r) => c.toBlob(r, 'image/jpeg', 0.95))).arrayBuffer());
    f.push({ head: { s: ++f.seq, x: 0, y: 0, f: 0, web: true, t: '네이버 : 로그인', v: 1, ...head }, jpg });
    await new Promise((r) => setTimeout(r, 120));
  };
};
const server = http.createServer((q, r) => {
  const name = q.url.slice(1).split('?')[0] || 'index.html', type = { html: 'text/html', css: 'text/css', js: 'text/javascript', woff2: 'font/woff2' }[name.split('.').pop()];
  try {
    let b = fs.readFileSync(path.join(web, path.basename(name)));
    if (name === 'index.html') b = b.toString().replace('<script src="screen.js">', `<script>(${fake})()</script><script src="screen.js">`);
    r.writeHead(200, { 'content-type': type }).end(b);
  } catch { r.writeHead(404).end(); }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));

const c = await start({ tag: 'screen' });
try {
  const url = `http://127.0.0.1:${server.address().port}/index.html`;
  const { targetId } = (await c.cdp('Target.createTarget', { url: 'about:blank' })).result;
  const { sessionId } = (await c.cdp('Target.attachToTarget', { targetId, flatten: true })).result;
  const cdp = (m, p) => c.cdp(m, p, sessionId);
  const size = (height) => cdp('Emulation.setDeviceMetricsOverride', { width: 384, height, deviceScaleFactor: 2, mobile: true });
  await size(790);
  await cdp('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  await cdp('Page.navigate', { url });
  const js = async (e) => { const r = (await cdp('Runtime.evaluate', { expression: e, awaitPromise: true, returnByValue: true })).result; if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || e); return r.result.value; };
  const shoot = async (name) => { if (!out) return; fs.mkdirSync(out, { recursive: true }); fs.writeFileSync(path.join(out, name + '.png'), Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).result.data, 'base64')); };
  const sent = async () => js('fake.sent.splice(0)'), calls = async () => js('fake.calls.splice(0)');
  const touch = (type, ...pts) => cdp('Input.dispatchTouchEvent', { type, touchPoints: pts.map(([x, y], id) => ({ x, y, id })) });
  const tap = async (x, y) => { await touch('touchStart', [x, y]); await sleep(40); await touch('touchEnd'); await sleep(60); };
  const near = (a, b, d = 2) => Math.abs(a - b) <= d;
  for (let i = 0; i < 50 && !(await js('!!document.querySelector(".ph-tabs")').catch(() => false)); i++) await sleep(50);
  await sleep(300);

  // 요청과 열기
  await shoot('hand-card');
  check('직접 할 일이 보임', (await js('document.querySelector(".ask-w").textContent')) === '네이버 로그인');
  await js('[...document.querySelectorAll(".big")].find((b) => b.textContent === "열기").click()');
  const area = await js('(() => { const r = document.querySelector(".rv-area").getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()');
  let got = await calls();
  check('여는 요청에 그림 자리의 크기', got.length === 1 && got[0][0] === 'handOpen' && got[0][1] === 'gm4x' && near(got[0][2], area.w) && near(got[0][3], area.h), { got, area });
  await js('pcHand(true, "")');
  const W = 690, H = Math.round((W * area.h) / area.w), k = area.w / W;
  await js(`fake.paint({ w: ${W}, h: ${H} }, '#eef', '아이디')`);
  await js(`fake.paint({ w: ${W}, h: ${H}, x: 200, y: 400, pw: 80, ph: 80 }, '#c33')`);
  const px = await js('[...document.querySelector("canvas").getContext("2d").getImageData(240, 440, 1, 1).data].concat([...document.querySelector("canvas").getContext("2d").getImageData(600, 440, 1, 1).data])');
  check('바뀐 곳만 덧그림', px[0] > 180 && px[2] < 80 && px[4] > 220 && px[6] > 235, px);
  await shoot('hand-view');

  // 누르기 · 굴리기 · 끌기 · 크게 보기
  await tap(area.x + 100, area.y + 200);
  got = await sent();
  check('누른 자리', got.length === 1 && got[0].t === 'tap' && near(got[0].x, 100 / k) && near(got[0].y, 200 / k) && got[0].v === 1, got);
  await touch('touchStart', [200, 500]);
  for (let i = 1; i <= 10; i++) { await touch('touchMove', [200 + (i % 2), 500 - i * 20]); await sleep(12); }
  await sleep(120);
  await touch('touchEnd');
  await sleep(200);
  got = await sent();
  const sum = got.reduce((a, e) => a + (e.dy || 0), 0);
  check('밀면 굴림', got.length > 1 && got.every((e) => e.t === 'wheel' && e.dx === 0) && near(sum, (200 / k) * 1.2, 40), { sum, want: (200 / k) * 1.2, got });
  await touch('touchStart', [60, 300]);
  await sleep(450);
  for (let i = 1; i <= 8; i++) { await touch('touchMove', [60 + i * 15, 302]); await sleep(20); }
  await touch('touchEnd');
  await sleep(100);
  got = await sent();
  check('길게 누르면 끌기', got[0]?.t === 'down' && near(got[0].x, 60 / k) && got.at(-1).t === 'up' && got.at(-2).t === 'move' && near(got.at(-2).x, 180 / k, 3) && (await calls()).some((x) => x[0] === 'buzz'), got);
  await touch('touchStart', [150, 300], [230, 300]);
  for (let i = 1; i <= 8; i++) { await touch('touchMove', [150 - i * 10, 300], [230 + i * 10, 300]); await sleep(12); }
  await touch('touchEnd');
  await sleep(60);
  const m = await js('document.querySelector("canvas").style.transform.match(/-?[\\d.]+/g).map(Number)');
  check('두 손가락으로 크게', near(m[2] / k, 3, 0.1) && !(await sent()).length, m);
  await tap(190, 300);
  got = await sent();
  check('크게 본 채로 누른 자리', got[0]?.t === 'tap' && near(got[0].x, (190 - m[0]) / m[2]) && near(got[0].y, (300 - area.y - m[1]) / m[2]), { got, m });
  await touch('touchStart', [200, 400]);
  for (let i = 1; i <= 5; i++) { await touch('touchMove', [200, 400 - i * 8]); await sleep(12); }
  await sleep(120);
  await touch('touchEnd');
  await sleep(120);
  check('크게 봤을 때는 그림부터 밀림', !(await sent()).length && (await js('document.querySelector("canvas").style.transform.match(/-?[\\d.]+/g).map(Number)'))[1] < m[1] - 30);
  check('뒤로는 크기부터 되돌림', (await js('pcBack()')) === true && near((await js('document.querySelector("canvas").style.transform.match(/-?[\\d.]+/g).map(Number)'))[2], k, 0.001));

  // 자판
  await calls();
  await tap(area.x + 100, area.y + 520);
  await js(`fake.paint({ w: ${W}, h: ${H}, f: 1 }, '#eef', '아이디')`);
  await size(470);
  await sleep(150);
  check('글 칸을 누르면 자판', (await calls()).some((x) => x[0] === 'keyboard' && x[1] === true) && (await js('document.activeElement.type')) === 'text');
  const seen = await js('(() => { const m = document.querySelector("canvas").style.transform.match(/-?[\\d.]+/g).map(Number), a = document.querySelector(".rv-area"); return { y: ' + 520 / k + ' * m[2] + m[1], h: a.clientHeight, k: m[2] }; })()');
  check('자판이 떠도 누른 자리가 보임', seen.y > 0 && seen.y < seen.h && near(seen.k, k, 0.001), seen);
  await shoot('hand-keys');
  await sent();
  await cdp('Input.insertText', { text: '홍길동' });
  await cdp('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
  await sleep(50);
  await cdp('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
  await sleep(50);
  got = await sent();
  check('쓴 글을 넣고 빈칸이면 엔터', got.length === 2 && got[0].s === '홍길동' && got[1].k === 'enter' && (await js('document.querySelector(".rv-keys .rv-in").value')) === '', got);
  await js(`fake.paint({ w: ${W}, h: ${H}, f: 2 }, '#eef', '비밀번호')`);
  check('비밀번호 칸이면 가림', (await js('document.querySelector(".rv-keys .rv-in").type')) === 'password');
  await js(`fake.paint({ w: ${W}, h: ${H}, f: 0 }, '#eef', '끝')`);
  await size(790);
  await sleep(100);
  check('글 칸을 벗어나면 닫힘', !(await js('document.querySelector(".rv").classList.contains("typing")')));

  // 화면 고르기 · 단추
  await sent();
  await js(`fake.value = [{ id: 't5', title: '네이버 : 로그인', sub: 'nid.example.com', on: true }, { id: 'w77', title: 'Claude', sub: 'claude', on: false }]`);
  await js('[...document.querySelectorAll(".rv-bar button")].at(-1).click()');
  await sleep(80);
  await shoot('hand-list');
  await js('[...document.querySelectorAll(".rv-row")][1].click()');
  got = await sent();
  check('다른 화면 고르기', got.map((e) => e.t).join() === 'list,go' && got[1].to === 'w77' && !(await js('!!document.querySelector(".rv-sheet")')), got);
  await js(`fake.paint({ w: 1200, h: 800, web: false, v: 2, t: 'Claude' }, '#fff', 'Claude')`);
  check('앱 창이면 웹 단추가 꺼짐', (await js('[...document.querySelectorAll(".rv-bar button:disabled")].length')) === 3);
  const a2 = await js('document.querySelector("canvas").style.transform.match(/-?[\\d.]+/g).map(Number)');
  await tap(area.x + 192, area.y + a2[1] + 100);
  got = await sent();
  check('다른 크기에서도 누른 자리', near(got[0]?.x, 600, 3) && near(got[0]?.y, 100 / a2[2], 3) && got[0]?.v === 2, got);

  // 끊김 · 끝
  await js('fake.push({ status: 503 })');
  await sleep(100);
  check('끊기면 알려 줌', (await js('document.querySelector(".rv-note").textContent')) === '다시 연결 중');
  await sleep(500);
  await js(`fake.paint({ w: 1200, h: 800, web: false, v: 2, t: 'Claude' }, '#fff', 'Claude')`);
  check('다시 이어짐', (await js('document.querySelector(".rv-note").textContent')) === '');
  await calls();
  await js('[...document.querySelectorAll(".rv-top button")].at(-1).click()');
  check('완료', JSON.stringify(await calls()) === '[["handEnd",true]]');
  await js('pcHand(false, "")');
  check('닫힘', !(await js('!!document.querySelector(".rv")')));
  await js('document.querySelectorAll(".ph-tabs button")[1].click()');
  await js('fake.state.hand = null; pcChanged()');
  await shoot('hand-tab');
  await js('[...document.querySelectorAll(".big")].find((b) => b.textContent === "PC 화면 열기").click()');
  check('내가 먼저 열기', (await calls())[0]?.[1] === '');
  await js(`pcHand(true, ""); fake.value = [{ id: 'w77', title: 'Claude', sub: 'claude', on: false }]; fake.push({ head: { s: 0, e: '「화면」에서 볼 창을 고르세요', pick: true }, jpg: new Uint8Array() })`);
  await sleep(150);
  await shoot('hand-pick');
  check('크롬이 꺼져 있으면 목록부터', (await js('document.querySelectorAll(".rv-row").length')) === 1 && (await js('document.querySelector(".rv-note").textContent')).includes('고르세요'));
  await js('document.querySelector(".rv-dim").click()');
  await js(`fake.push({ head: { s: 0, e: '「화면」에서 볼 창을 고르세요', pick: true }, jpg: new Uint8Array() })`);
  await sleep(900);
  check('닫은 목록을 다시 띄우지 않음', !(await js('!!document.querySelector(".rv-sheet")')));
  await js('pcHand(false, "PC가 잠겨 있음")');
  check('못 열면 까닭을 보여 줌', (await js('document.getElementById("toast").textContent')) === 'PC가 잠겨 있음' && !(await js('!!document.querySelector(".rv")')));
} catch (e) { bad++; console.log('FAIL', e.stack); } finally { await c.stop(); server.close(); }
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

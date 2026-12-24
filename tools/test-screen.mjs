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
  const f = { sent: [], calls: [], frames: [], wake: null, seq: 0, state, value: null, asks: [], dead: false, sheets: [] };
  window.fake = f;
  window.pcApp = new Proxy({
    state: () => JSON.stringify(state),
    handSend: (e, id) => { f.sent.push(JSON.parse(e)); if (id) setTimeout(() => pcReply(id, f.fail ? { ok: false, text: '응답 없음' } : { ok: true, value: f.value }), 5); },
  }, { get: (t, k) => t[k] || ((...a) => { f.calls.push([k, ...a]); }) });
  const real = window.fetch;
  window.fetch = async (u, o) => {
    const m = String(u).match(/^(sheets|sheet|row)(?:\?id=(\d+)(?:&gone=([01]))?)?$/);
    if (m) {
      f.asks.push(u);
      if (f.dead) return new Response('', { status: 503 });
      const t = f.sheets.find((s) => s.id === +m[2]);
      if (m[1] === 'row') { for (const s of f.sheets) for (const r of s.rows) if (r.id === +m[2]) r.gone = m[3] === '1'; return Response.json({}); }
      const live = (s) => s.rows.filter((r) => !r.gone);
      return Response.json(m[1] === 'sheet' ? { ...t, rows: live(t) } : { sheets: f.sheets.map((s) => ({ id: s.id, name: s.name, n: live(s).length, at: s.rows[0].at })) });
    }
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
  for (const n of ['위', '아래', '왼쪽', '오른쪽']) await js(`document.querySelector('.rv-keys [aria-label="${n}"]').click()`);
  await js(`[...document.querySelectorAll('.rv-keys .btn')].find((b) => b.textContent === 'Esc').click()`);
  await sleep(50);
  got = await sent();
  check('화살표와 Esc', got.map((x) => x.k).join() === 'up,down,left,right,esc' && (await js('document.querySelector(".rv").classList.contains("typing")')), got);
  const fits = await js('[...document.querySelectorAll(".rv-keys .btn")].every((b) => { const r = b.getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && r.height >= 32 && b.scrollWidth <= b.clientWidth; })');
  check('글쇠가 잘리지 않음', fits);
  await js(`fake.paint({ w: ${W}, h: ${H}, f: 2 }, '#eef', '비밀번호')`);
  check('비밀번호 칸이면 가림', (await js('document.querySelector(".rv-keys .rv-in").type')) === 'password');
  await js(`fake.paint({ w: ${W}, h: ${H}, f: 0 }, '#eef', '끝')`);
  await size(790);
  await sleep(100);
  check('글 칸을 벗어나면 닫힘', !(await js('document.querySelector(".rv").classList.contains("typing")')));

  await calls();
  await js('[...document.querySelectorAll(".rv-bar button")][0].click()');
  check('글 칸이 아니면 글쇠만', (await js('document.querySelector(".rv").classList.contains("typing")')) && !(await calls()).some((x) => x[0] === 'keyboard'));
  await js('fake.fail = true; document.querySelector(".rv-keys .rv-in").value = "긴 글"; [...document.querySelectorAll(".rv-keys .btn")][0].click()');
  await sleep(60);
  check('못 넣으면 쓴 글이 남음', (await js('document.querySelector(".rv-keys .rv-in").value')) === '긴 글');
  await js('fake.fail = false; pcBack()');

  // 화면 고르기 · 단추
  await sent();
  await js(`fake.value = [{ id: 't5', title: '네이버 : 로그인', sub: 'nid.example.com', on: true }, { id: 'w77', title: 'Claude', sub: 'claude', on: false }]`);
  await js('[...document.querySelectorAll(".rv-bar button")].at(-1).click()');
  await sleep(80);
  await shoot('hand-list');
  await js('pcBack(); for (let i = 0; i < 3; i++) [...document.querySelectorAll(".rv-bar button")].at(-1).click()');
  await sleep(80);
  check('거듭 눌러도 목록은 하나', (await js('document.querySelectorAll(".rv > .rv-dim").length')) === 1);
  await sent();
  await js('pcBack(); [...document.querySelectorAll(".rv-bar button")].at(-1).click()');
  await sleep(80);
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
  check('뒤로는 앱을 내림', (await js('pcBack()')) === false && (await js('!!document.querySelector(".rv")')));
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
  // 결과
  const names = () => js('[...document.querySelectorAll(".cell .n")].map((e) => e.textContent).join()'), press = (t) => js(`[...document.querySelectorAll("button")].find((b) => b.textContent.startsWith(${JSON.stringify(t)})).click()`);
  await js('pcHand(false, "")');
  await js('document.querySelectorAll(".ph-tabs button")[2].click()'); await sleep(80);
  check('모은 것이 없으면 그렇게 보임', (await js('document.querySelector(".none").textContent')) === '모은 것 없음');
  await js(`(() => { const at = Date.now(), row = (id, ...v) => ({ id, at: at - id * 60000, v }); fake.sheets = [
    { id: 1, name: '물티슈 가격', cols: ['상품', '가격', '평점', '날짜', '링크'], rows: [
      row(1, '순한 물티슈 100매 10팩 <b>대용량</b>', '12,900원', 4.8, '2026-12-24', 'https://www.shop.test/a?b=1'), row(2, '엠보싱 캡형', '9,800원', 4.5, '2026-12-03', 'https://mall.test/2'), row(3, '휴대용', 101000, null, '2025-11-30', null)] },
    { id: 2, name: '루틴', cols: ['이름', '상태', '결과'], rows: [row(9, '아침', '완료', '3개 됨 (95초)')] }]; pcChanged(); })()`); await sleep(80);
  check('표 목록', (await js('[...document.querySelectorAll(".set .n")].map((e) => e.textContent).join()')) === '물티슈 가격,루틴' && (await js('document.querySelector(".set .v").textContent')).startsWith('3줄 · '));
  await shoot('data-list');
  await press('물티슈 가격'); await sleep(80);
  check('표를 열면 새것부터', (await names()) === '순한 물티슈 100매 10팩 <b>대용량</b>,엠보싱 캡형,휴대용' && (await js('document.querySelector(".ph-title").textContent')) === '물티슈 가격', await names());
  check('줄에 값이 짧게 보임', (await js('document.querySelector(".cell").innerText')).includes('12,900원') && (await js('document.querySelector(".cell .p").textContent')) === '4.8 · 2026-12-24 · shop.test', await js('document.querySelector(".cell").innerText'));
  await press('가격');
  check('값의 크기로 정렬', (await names()) === '엠보싱 캡형,순한 물티슈 100매 10팩 <b>대용량</b>,휴대용', await names());
  await shoot('data-sheet');
  await press('가격 ↑');
  check('다시 누르면 거꾸로', (await names()).startsWith('휴대용,순한'), await names());
  await press('날짜');
  check('날짜는 날짜 차례로', (await names()) === '휴대용,엠보싱 캡형,순한 물티슈 100매 10팩 <b>대용량</b>', await names());
  await press('평점'); await press('평점 ↑');
  check('빈 칸은 늘 뒤에', (await names()).endsWith(',휴대용'), await names());
  await calls();
  await press('순한'); await shoot('data-row');
  check('줄을 누르면 모든 칸이 나옴', (await js('document.querySelectorAll(".rv-sheet .facts li").length')) === 5);
  await js('pcChanged()'); await sleep(80);
  check('새로 그려도 떠 있음', await js('!!document.querySelector(".rv-sheet")'));
  await press('열기');
  check('링크는 브라우저로', JSON.stringify(await calls()) === '[["link","https://www.shop.test/a?b=1"]]' && !(await js('!!document.querySelector(".rv-sheet")')));
  await press('엠보싱'); await press('지우기'); await sleep(120);
  check('지우면 사라짐', !(await names()).includes('엠보싱') && (await js('fake.asks')).includes('row?id=2&gone=1'), await names());
  await shoot('data-undo');
  check('되돌리기는 목록을 내려도 보임', (await js('getComputedStyle(document.querySelector(".undo")).position')) === 'sticky');
  await press('되돌리기'); await sleep(120);
  check('되돌리기', (await names()).includes('엠보싱') && !(await js('document.body.innerText')).includes('되돌리기'));
  await press('엠보싱'); await js('pcBack()');
  check('뒤로: 줄부터 닫음', !(await js('!!document.querySelector(".rv-sheet")')) && (await names()).includes('엠보싱'));
  await js('pcBack()'); await sleep(80);
  check('뒤로: 표 목록으로', (await js('document.querySelector(".ph-title").textContent')) === '결과' && (await js('document.querySelectorAll(".set").length')) === 2);
  await js('fake.dead = true; pcChanged()'); await sleep(80);
  check('끊겨도 보던 목록은 남음', (await js('document.querySelectorAll(".set").length')) === 2);
  await press('루틴'); await sleep(80);
  check('못 읽으면 까닭을 보여 줌', (await js('document.querySelector(".none").textContent')) === 'PC에 못 닿음');
  await js('fake.dead = false; pcChanged()'); await sleep(80);
  check('다시 닿으면 나옴', (await names()) === '아침');
  await js('pcBack(), pcBack()'); await sleep(50);
  check('뒤로: 승인으로', (await js('document.querySelector(".ph-title").textContent')) === '승인');

  await js('pcHand(false, "PC가 잠겨 있음")');
  check('못 열면 까닭을 보여 줌', (await js('document.getElementById("toast").textContent')) === 'PC가 잠겨 있음' && !(await js('!!document.querySelector(".rv")')));
} catch (e) { bad++; console.log('FAIL', e.stack); } finally { await c.stop(); server.close(); }
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

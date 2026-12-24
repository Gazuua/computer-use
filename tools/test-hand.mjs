// 폰의 원격 화면 시험: 가짜 폰(P-256 열쇠)으로 열고 보고 누른다. 보이는 크롬과 진짜 마우스를 쓴다. node tools/test-hand.mjs [그림을 둘 폴더]
import { spawn } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { sleep, start } from './chrome.mjs';

const PORT = 7942, HOST = `test.invalid:${PORT}`, LOGIN = 'me@test.invalid', out = process.argv[2];
const bin = path.resolve(import.meta.dirname, '../engine/target/release');
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : `\n${typeof extra === 'string' ? extra : JSON.stringify(extra)}`); };

const html = (title, body) => `<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width"><title>${title}</title><body style="font-family:sans-serif;margin:12px">${body}`;
const pages = {
  '/login': html('로그인 시험', `<input id=user aria-label="아이디" style="width:200px;height:32px"><br><input id=pw type=password aria-label="비밀번호" style="width:200px;height:32px"><br>
<button id=go style="height:36px" onclick="res.textContent=user.value+'/'+pw.value.length+'/'+event.isTrusted">로그인</button> <b id=res></b><br>
<select id=sel style="height:30px"><option>하나</option><option>둘</option><option>셋</option></select><br>
<div id=track style="position:relative;width:300px;height:44px;background:#ddd;margin:8px 0"><div id=knob style="position:absolute;left:0;width:44px;height:44px;background:#357"></div></div><b id=cap>안 맞춤</b><br>
<button id=pop style="height:36px" onclick="window.open('/social','s','width=420,height=420')">다른 계정으로</button> <a id=blank href="/agree" target=_blank>약관</a> <a id=next href="/second">다음</a><div style="height:3000px;background:linear-gradient(#fff,#8ac)"></div>
<script>let from=null,n=0;knob.onpointerdown=(e)=>{from=e.clientX;n=0;knob.setPointerCapture(e.pointerId)};knob.onpointermove=(e)=>{if(from===null)return;n++;knob.style.left=Math.max(0,Math.min(256,e.clientX-from))+'px'};
knob.onpointerup=(e)=>{const x=parseFloat(knob.style.left);from=null;cap.textContent=Math.abs(x-150)<6&&n>5&&e.isTrusted?'맞춤':'틀림 '+x+' '+n}</script>`),
  '/social': html('계정 고르기', `<button id=ok style="width:200px;height:60px" onclick="opener.document.getElementById('res').textContent='소셜 됨';window.close()">이 계정</button>`),
  '/agree': html('약관 페이지', `<button id=yes style="width:200px;height:60px" onclick="document.title='동의함'">동의</button>`),
  '/second': html('둘째 페이지', '<p>둘째</p>'),
  '/other': html('다른 탭', '<p>다른 탭</p>'),
};
const web = http.createServer((q, r) => r.writeHead(pages[q.url] ? 200 : 404, { 'content-type': 'text/html' }).end(pages[q.url] || ''));
await new Promise((r) => web.listen(0, '127.0.0.1', r));
const site = `http://127.0.0.1:${web.address().port}`;

const ask = (method, url, body) => new Promise((done) => {
  const data = body && JSON.stringify(body), headers = { Host: HOST, 'Tailscale-User-Login': LOGIN, 'X-Pc-Approve': '1' };
  const r = http.request({ host: '127.0.0.1', port: PORT, method, path: url, headers: data ? { ...headers, 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(data) } : headers }, (res) => {
    const t = []; res.on('data', (d) => t.push(d)); res.on('end', () => { const b = Buffer.concat(t); let j = null; try { j = JSON.parse(b); } catch {} done({ status: res.statusCode, b, j }); });
  });
  r.on('error', (e) => done({ status: 0, j: null, e })); r.end(data);
});
const keys = () => { const k = crypto.generateKeyPairSync('ec', { namedCurve: 'P-256' }); return { ...k, hex: k.publicKey.export({ type: 'spki', format: 'der' }).toString('hex') }; };
const sign = (k, text) => crypto.sign('sha256', Buffer.from(text), k.privateKey).toString('hex');
const nonce = (n) => { const b = Buffer.alloc(12); b.writeBigUInt64BE(BigInt(n), 4); return b; };

/** 앱의 Remote.java와 같은 일을 한다 */
class Phone {
  constructor(card) {
    this.code = card.code; this.body = card.body; this.eph = keys(); this.n = 0; this.s = 0; this.st = {}; this.kinds = [];
    const theirs = crypto.createPublicKey({ key: Buffer.from(JSON.parse(card.body).key, 'hex'), format: 'der', type: 'spki' });
    const shared = crypto.diffieHellman({ privateKey: this.eph.privateKey, publicKey: theirs }), h = crypto.createHash('sha256').update(card.body).digest();
    [this.up, this.down] = ['up', 'down'].map((w) => crypto.createHash('sha256').update(`pc-hand ${w}\n`).update(shared).update(h).update(this.eph.hex).digest());
  }
  open(k, kind = 'pc-hand') { return ask('POST', '/api/open', { code: this.code, key: this.eph.hex, sig: sign(k, `${kind}\n${this.body}\n${this.eph.hex}`), w: 384, h: 640 }); }
  unseal(b, tag) {
    const d = crypto.createDecipheriv('aes-256-gcm', this.down, nonce(b.readBigUInt64BE(0)));
    d.setAAD(Buffer.from(tag)); d.setAuthTag(b.subarray(-16));
    return Buffer.concat([d.update(b.subarray(8, -16)), d.final()]);
  }
  seal(n, text) { const c = crypto.createCipheriv('aes-256-gcm', this.up, nonce(n)); c.setAAD(Buffer.from('input')); return Buffer.concat([c.update(text), c.final(), c.getAuthTag()]).toString('hex'); }
  frame() { return (this.wait ??= this.get().finally(() => { this.wait = null; })); }
  async get() {
    const r = await ask('GET', `/api/frame?code=${this.code}&since=${this.s}`);
    if (r.status !== 200) return { end: r.j?.text || r.status };
    const p = this.unseal(r.b, 'frame'), n = p.readUInt16BE(0), h = JSON.parse(p.subarray(2, 2 + n)), jpg = p.subarray(2 + n);
    if (h.w) this.st = h;
    this.s = h.s;
    this.kinds.push({ x: h.x, y: h.y, bytes: jpg.length });
    return { ...h, jpg };
  }
  /** 전체를 새로 */
  async whole() { await this.see(() => false, 50); this.s = 0; this.wait = null; return this.frame(); }
  /** 화면이 멎거나 want가 맞을 때까지 받는다 */
  async see(want, ms = 6000) {
    const end = Date.now() + ms;
    let f;
    for (;;) {
      const x = await Promise.race([this.frame(), sleep(Math.max(0, end - Date.now()))]);
      f = x || f || {};
      if (!x || f.end || f.e || want(f)) return f;
    }
  }
  async send(...events) {
    const n = ++this.n, r = await ask('POST', '/api/input', { code: this.code, n, data: this.seal(n, JSON.stringify(events)) });
    return r.status === 200 ? JSON.parse(this.unseal(r.b, `input ${n}`)) : { ok: false, text: r.j?.text };
  }
}

const c = await start({ headless: false, tag: 'hand' }), { pc, act, evaluate, tmp } = c;
const relayDir = path.join(tmp, 'local/pc-relay');
fs.mkdirSync(relayDir, { recursive: true });
fs.writeFileSync(path.join(relayDir, 'config.json'), JSON.stringify({ port: PORT, host: HOST, login: LOGIN }));
const relay = spawn(path.join(bin, 'pc-relay.exe'), [], { env: { ...c.env, LOCALAPPDATA: path.join(tmp, 'local') }, stdio: 'ignore' });
const kids = [relay];
const t0 = Date.now(), lap = (t) => console.log(`-- ${t} ${((Date.now() - t0) / 1000).toFixed(1)}초`);
try {
  const me = keys(), other = keys();
  let r = await act({ open: `${site}/other` }, { open: `${site}/login` });
  const tab = r.out.match(/t(\d+) chrome "로그인 시험"/)?.[0].split(' ')[0];
  check('등록된 폰이 없으면 알려 줌', (await pc('hand', tab, '로그인')).out.includes('등록된 폰이 없음'));
  fs.writeFileSync(path.join(tmp, 'none.json'), JSON.stringify({ key: me.hex, name: '시험 폰' }));
  const at0 = await evaluate('/login', 'JSON.stringify([innerWidth, devicePixelRatio, screenX])');

  // 열기
  r = await pc('hand', tab, '시험 로그인');
  const code = r.out.match(/\[(\w{4})\]/)?.[1];
  const card = (await ask('GET', '/api/poll?since=0&wait=0')).j.hand;
  check('폰에 할 일이 감', card?.code === code && JSON.parse(card.body).what === '시험 로그인' && JSON.parse(card.body).place.includes('로그인 시험'), r.out);
  const p = new Phone(card);
  check('다른 열쇠의 서명 거절', !(await p.open(other)).j.ok);
  check('승인용 서명 거절', !(await p.open(me, 'pc-approve')).j.ok);
  { const q = new Phone(card); const s = await ask('POST', '/api/open', { code, key: q.eph.hex, sig: sign(me, `pc-hand\n${card.body}\n${p.eph.hex}`), w: 384, h: 640 }); check('폰의 일회용 열쇠를 바꾸면 거절', !s.j.ok, s.j); }
  check('열기 전에는 안 보임', (await p.frame()).end);
  r = await p.open(me);
  check('지문 서명으로 열림', r.j?.ok, r.j);
  const waiting = pc('wait', code);
  let f = await p.see((x) => x.t?.includes('로그인 시험'));
  await sleep(500);
  f = await p.whole();
  if (out) { fs.mkdirSync(out, { recursive: true }); fs.writeFileSync(path.join(out, 'hand-1.jpg'), f.jpg); }
  let g = JSON.parse(await evaluate('/login', 'JSON.stringify([innerWidth, devicePixelRatio, innerHeight])'));
  check('폰 폭으로 보임', Math.abs(g[0] - 384) <= 6 && Math.abs(f.w / f.h - 384 / 640) < 0.06 && f.web, { g, f: { ...f, jpg: f.jpg?.length } });
  check('첫 그림은 전체', f.x === 0 && f.y === 0 && f.jpg.readUInt16BE(0) === 0xffd8, f);
  lap('열기');

  // Claude는 볼 수 없음
  for (const a of [['look'], ['look', tab], ['shot', tab], ['do', '[{"key":"a"}]'], ['table', tab]]) check(`하는 동안 막힘: ${a[0]}`, (await pc(...a)).out.includes('직접 하는 중'));

  // 누르고 쓰기. 자리는 페이지에 물어 그림의 자리로 바꾼다
  const spot = async (page, el, dx = 0.5, dy = 0.5) => {
    const [x, y, w, h, ih, d, iw] = JSON.parse(await evaluate(page, `(()=>{const r=document.querySelector('${el}').getBoundingClientRect();return JSON.stringify([r.left,r.top,r.width,r.height,innerHeight,devicePixelRatio,innerWidth])})()`));
    return { x: (p.st.w - iw * d) / 2 + (x + w * dx) * d, y: p.st.h - ih * d - 1 + (y + h * dy) * d, v: p.st.v };
  };
  const text = (page, el) => evaluate(page, `document.querySelector('${el}').textContent`);
  const until = async (fn, ms = 4000) => { const end = Date.now() + ms; let v; while (!(v = await fn()) && Date.now() < end) await sleep(60); return v; };
  await p.send({ t: 'tap', ...await spot('/login', '#user') });
  f = await p.see((x) => x.f === 1, 3000);
  check('글 칸이면 자판', f.f === 1, f.f);
  p.kinds = [];
  await p.send({ t: 'text', s: '홍길동-1' });
  await p.see(() => false, 700);
  check('바뀐 곳만 보냄', p.kinds.some((k) => k.bytes) && p.kinds.every((k) => k.bytes < 20_000), p.kinds);
  await p.send({ t: 'tap', ...await spot('/login', '#pw') });
  f = await p.see((x) => x.f === 2, 3000);
  check('비밀번호 칸이면 가린 자판', f.f === 2, f.f);
  await p.send({ t: 'text', s: 'Zq9!비번secret' });
  await p.send({ t: 'tap', ...await spot('/login', '#go') });
  check('로그인', await until(async () => (await text('/login', '#res')) === '홍길동-1/12/true'), await text('/login', '#res'));

  // 남이 끼어들기
  const was = p.n;
  { const n = ++p.n, data = p.seal(n, JSON.stringify([{ t: 'text', s: 'x' }])), go = () => ask('POST', '/api/input', { code, n, data }); const a = await go(), b = await go(); check('같은 입력 다시 넣기 거절', a.status === 200 && b.status === 410, [a.status, b.status]); }
  { const q = new Phone(card); check('다른 열쇠의 입력 거절', (await ask('POST', '/api/input', { code, n: was + 50, data: q.seal(was + 50, '[{"t":"key","k":"tab"}]') })).status === 410); }
  check('정한 키만 보냄', !(await p.send({ t: 'key', k: 'win+r' })).ok);
  check('화면이 바뀐 뒤의 옛 자리는 버림', !(await p.send({ t: 'tap', x: 5, y: 5, v: 999 })).ok);
  lap('입력');

  // 밀기 캡차 · 목록 · 굴리기
  const k = await spot('/login', '#knob'), d = JSON.parse(await evaluate('/login', 'devicePixelRatio'));
  await p.send({ t: 'down', ...k });
  for (let i = 1; i <= 15; i++) await p.send({ t: 'move', x: k.x + 10 * i * d, y: k.y + (i % 3), v: k.v }).then(() => sleep(12));
  await p.send({ t: 'up' });
  check('밀어서 맞추기', await until(async () => (await text('/login', '#cap')) === '맞춤', 1500), await text('/login', '#cap'));
  await p.send({ t: 'tap', ...await spot('/login', '#sel') });
  await sleep(500); f = await p.whole();
  if (out) fs.writeFileSync(path.join(out, 'hand-2.jpg'), f.jpg);
  await p.send({ t: 'key', k: 'down' }, { t: 'key', k: 'enter' });
  check('펼친 목록에서 고르기', await until(async () => (await evaluate('/login', 'sel.value')) === '둘', 1500), await evaluate('/login', 'sel.value'));
  await p.see((x) => x.w === g[0] * d, 600);
  await p.send({ t: 'wheel', x: 200, y: 600, v: p.st.v, dx: 0, dy: 480 });
  check('굴리기', await until(async () => (await evaluate('/login', 'scrollY')) > 100, 1500), await evaluate('/login', 'scrollY'));
  await p.send({ t: 'wheel', x: 200, y: 600, v: p.st.v, dx: 0, dy: -3000 });
  await until(async () => (await evaluate('/login', 'scrollY')) === 0, 1500);
  lap('밀기 · 목록 · 굴리기');

  // 로그인하려고 뜬 창 · 새 탭
  await p.send({ t: 'tap', ...await spot('/login', '#pop') });
  f = await p.see((x) => x.t?.includes('계정 고르기'));
  check('새로 뜬 창으로 따라감', f.t?.includes('계정 고르기'), f.t);
  await sleep(400); await p.see((x) => x.x !== undefined, 500);
  await p.send({ t: 'tap', ...await spot('/social', '#ok') });
  f = await p.see((x) => x.t?.includes('로그인 시험'));
  check('닫히면 돌아옴', f.t?.includes('로그인 시험') && (await text('/login', '#res')) === '소셜 됨', [f.t, f.e, f.end, await text('/login', '#res')]);
  await p.send({ t: 'tap', ...await spot('/login', '#blank') });
  f = await p.see((x) => x.t?.includes('약관 페이지'), 9000);
  await sleep(500);
  g = JSON.parse(await evaluate('/agree', 'JSON.stringify([innerWidth])'));
  check('새 탭도 폰에 맞춤', f.t?.includes('약관 페이지') && Math.abs(g[0] - 384) <= 6, [f.t, g]);
  await p.see((x) => x.x !== undefined, 500);
  await p.send({ t: 'tap', ...await spot('/agree', '#yes') });
  f = await p.see((x) => x.t?.includes('동의함'));
  check('새 탭에서 누름', f.t?.includes('동의함'), f.t);
  lap('새 창 · 새 탭');

  // 다른 화면 고르기 · 페이지 넘기기
  let l = (await p.send({ t: 'list' })).value;
  const pick = (t) => l.find((x) => x.title.includes(t))?.id;
  check('고를 화면 목록', pick('다른 탭') && pick('로그인 시험') && l.filter((x) => x.on).length === 1, l);
  r = await p.send({ t: 'go', to: pick('로그인 시험') });
  f = await p.see((x) => x.t?.includes('로그인 시험'));
  check('떼어 둔 탭으로 돌아가기', r.ok && f.t?.includes('로그인 시험'), [r, f.t]);
  await p.send({ t: 'tap', ...await spot('/login', '#next') });
  f = await p.see((x) => x.t?.includes('둘째'));
  check('페이지를 넘겨도 폰 폭', await until(async () => Math.abs((await evaluate('/second', 'innerWidth')) - 384) <= 6, 2000), await evaluate('/second', 'innerWidth'));
  await p.send({ t: 'wide', on: true });
  check('PC 폭으로', await until(async () => (await evaluate('/second', 'innerWidth')) > 1000, 2000), await evaluate('/second', 'innerWidth'));
  await p.send({ t: 'nav', to: 'back' });
  f = await p.see((x) => x.t?.includes('로그인 시험'));
  check('뒤로', f.t?.includes('로그인 시험'), f.t);
  r = await p.send({ t: 'go', to: pick('다른 탭') });
  f = await p.see((x) => x.t?.includes('다른 탭'));
  check('다른 탭으로', r.ok && f.t?.includes('다른 탭'), [r, f.t]);
  lap('다른 화면');

  // 앱이 꺼졌다 켜진 뒤 이어서
  const mine = (await ask('POST', '/api/hand', {})).j, p2 = new Phone(JSON.parse(mine.text));
  r = await p2.open(me);
  f = await p2.see((x) => x.w);
  check('이어서 열기', r.j.ok && f.t?.includes('다른 탭'), [r.j, f.t]);
  check('앞의 연결은 끝남', (await p.frame()).end);

  // 끝내기
  await p2.send({ t: 'end', ok: true });
  const w = await waiting;
  check('Claude가 결과를 받음', w.code === 0 && w.out.includes('마쳤음'), w.out);
  check('끝난 뒤에는 안 보임', (await p2.frame()).end);
  const st = (await ask('GET', '/api/poll?since=0&wait=0')).j;
  check('기록에 남음', st.recent[0].end === '완료' && st.recent[0].what === '시험 로그인' && !st.live, st.recent[0]);
  r = await pc('look');
  const order = r.out.split('\n').filter((x) => /^t\d/.test(x));
  const wins = JSON.parse(await evaluate('/login', 'JSON.stringify([innerWidth, devicePixelRatio, screenX])'));
  check('탭이 제자리로', order.length === 4 && r.out.split('\n').filter((x) => /^w\d+ chrome/.test(x) && /시험|약관|동의|다른 탭|blank/.test(x)).length === 1, r.out);
  check('배율이 원래대로', wins[1] === JSON.parse(at0)[1], [at0, wins]);
  check('기록에 친 글이 없음', !fs.readdirSync(path.join(tmp, 'log')).some((x) => /secret|홍길동/.test(fs.readFileSync(path.join(tmp, 'log', x), 'utf8'))));
  lap('끝내기');

  // 앱의 창
  const form = `Add-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form -Property @{ Text='pc-hand-app'; Width=420; Height=300; StartPosition='Manual'; Location='600,200' }
$t = New-Object Windows.Forms.TextBox -Property @{ Top=20; Left=20; Width=200; UseSystemPasswordChar=$true }; $f.Controls.Add($t)
$b = New-Object Windows.Forms.Button -Property @{ Text='인증'; Top=60; Left=20; Width=160; Height=40 }; $b.Add_Click({ $f.Text = 'pc-hand-app ' + $t.Text.Length; }); $f.Controls.Add($b)
$c = New-Object Windows.Forms.Button -Property @{ Text='약관'; Top=120; Left=20; Width=160; Height=40 }; $f.Controls.Add($c)
$c.Add_Click({ $script:g = New-Object Windows.Forms.Form -Property @{ Text='pc-hand-child'; Width=300; Height=200; StartPosition='Manual'; Location='650,250' }
  $script:q = New-Object Windows.Forms.Timer -Property @{ Interval=1500 }; $script:q.Add_Tick({ $script:q.Stop(); $script:g.Close() }); $script:q.Start(); $script:g.Show() })
$k = New-Object Windows.Forms.Timer -Property @{ Interval=40000 }; $k.Add_Tick({ $f.Close() }); $k.Start(); [void]$f.ShowDialog()`;
  kids.push(spawn('pwsh', ['-NoProfile', '-Command', form], { stdio: 'ignore' }));
  await until(async () => (await pc('look')).out.includes('pc-hand-app'), 8000);
  r = await pc('hand', 'pc-hand-app', '앱 인증');
  const p3 = new Phone((await ask('GET', '/api/poll?since=0&wait=0')).j.hand);
  r = await p3.open(me);
  f = await p3.see((x) => x.t?.includes('pc-hand-app'));
  if (out) fs.writeFileSync(path.join(out, 'hand-3.jpg'), f.jpg);
  check('앱의 창', r.j.ok && f.t?.includes('pc-hand-app') && !f.web && f.w > 380 && f.w < 440, [r.j, { ...f, jpg: 0 }]);
  await p3.send({ t: 'tap', x: 100, y: 64, v: f.v });
  f = await p3.see((x) => x.f === 2, 3000);
  check('앱의 비밀번호 칸', f.f === 2, f.f);
  await p3.send({ t: 'text', s: 'abc12' });
  await p3.send({ t: 'tap', x: 100, y: 112, v: p3.st.v });
  f = await p3.see((x) => x.t === 'pc-hand-app 5', 3000);
  check('앱에서 쓰고 누름', f.t === 'pc-hand-app 5', f.t);
  await p3.send({ t: 'tap', x: 100, y: 172, v: p3.st.v });
  f = await p3.see((x) => x.t === 'pc-hand-child', 3000);
  check('고른 앱이 띄운 창은 따라감', f.t === 'pc-hand-child', f.t);
  f = await p3.see((x) => x.t === 'pc-hand-app 5', 4000);
  check('그 창이 닫히면 돌아옴', f.t === 'pc-hand-app 5', f.t);

  // 고르지 않은 앱이 앞에 뜸
  const seen = path.join(tmp, 'else-front');
  kids.push(spawn('pwsh', ['-NoProfile', '-Command', `Add-Type -AssemblyName System.Windows.Forms
$u = Add-Type -PassThru -Name U -Namespace T -MemberDefinition '[DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();'
$f = New-Object Windows.Forms.Form -Property @{ Text='pc-hand-else'; Width=420; Height=300; StartPosition='Manual'; Location='620,220' }
$f.Add_Shown({ $u::mouse_event(1, 0, 0, 0, [UIntPtr]::Zero); [void]$u::SetForegroundWindow($f.Handle); if ($u::GetForegroundWindow() -eq $f.Handle) { Set-Content '${seen}' 1 } })
$k = New-Object Windows.Forms.Timer -Property @{ Interval=20000 }; $k.Add_Tick({ $f.Close() }); $k.Start(); [void]$f.ShowDialog()`], { stdio: 'ignore' }));
  const titles = new Set(), end = Date.now() + 8000;
  let late = 0;
  while (Date.now() < end && !(late && Date.now() > late)) { const x = await p3.see(() => true, 150); if (x.t) titles.add(x.t); if (!late && fs.existsSync(seen)) late = Date.now() + 1200; }
  check('다른 앱이 앞에 떠도 안 보여 줌', late && [...titles].every((t) => t === 'pc-hand-app 5'), [late, [...titles]]);
  await p3.whole();
  await p3.send({ t: 'tap', x: 100, y: 64, v: p3.st.v }, { t: 'text', s: 'de' }, { t: 'tap', x: 100, y: 112, v: p3.st.v });
  f = await p3.see((x) => x.t === 'pc-hand-app 7', 3000);
  check('보던 앱을 이어서 누름', f.t === 'pc-hand-app 7', f.t);
  await p3.send({ t: 'end', ok: false });
  check('그만두기', (await pc('wait', p3.code)).out.includes('하지 않고 닫음'));
  lap('앱');

  // 크롬이 꺼져 있을 때
  await c.cdp('Browser.close').catch(() => {});
  await until(async () => (await pc('status')).out.includes('크롬 연결 안 됨'), 5000);
  await act({ focus: 'pc-hand-app' });
  const p4 = new Phone(JSON.parse((await ask('POST', '/api/hand', {})).j.text));
  r = await p4.open(me);
  f = await p4.frame();
  check('맨 앞 창을 마음대로 열지 않음', r.j.ok && f.pick && f.e?.includes('고르세요') && !f.jpg.length && !f.t, [r.j, { ...f, jpg: f.jpg?.length }]);
  check('고르기 전에는 입력도 안 됨', !(await p4.send({ t: 'text', s: 'x' })).ok && !(await p4.send({ t: 'tap', x: 5, y: 5, v: 0 })).ok);
  l = (await p4.send({ t: 'list' })).value;
  r = await p4.send({ t: 'go', to: pick('pc-hand-app') });
  f = await p4.see((x) => x.t?.includes('pc-hand-app'));
  check('고른 창을 보여 줌', r.ok && f.t === 'pc-hand-app 7' && f.jpg.length, [r, f.t]);
  // 터미널에서 고르는 창 (화살표 · 엔터 · Esc)
  const typed = path.join(tmp, 'typed.txt');
  fs.writeFileSync(typed + '.mjs', `import fs from 'node:fs'; process.stdin.setRawMode(true); process.stdin.on('data', (d) => fs.appendFileSync(${JSON.stringify(typed)}, d.toString('hex') + ' ')); setTimeout(() => process.exit(), 20000);`);
  kids.push(spawn('wt.exe', ['-w', 'new', '--title', 'pc-hand-term', '--suppressApplicationTitle', process.execPath, typed + '.mjs'], { stdio: 'ignore' }));
  await until(async () => (l = (await p4.send({ t: 'list' })).value).some((x) => x.title.includes('pc-hand-term')), 6000);
  r = await p4.send({ t: 'go', to: pick('pc-hand-term') });
  f = await p4.see((x) => x.t?.includes('pc-hand-term'), 3000);
  await sleep(300);
  for (const k of ['up', 'down', 'right', 'left', 'enter', 'esc']) await p4.send({ t: 'key', k });
  const read = () => fs.existsSync(typed) ? fs.readFileSync(typed, 'utf8').trim() : '';
  await until(() => read().split(' ').length >= 6, 2000);
  check('터미널에 화살표가 들어감', r.ok && read() === '1b5b41 1b5b42 1b5b43 1b5b44 0d 1b', [r, f.t, read()]);
  await act({ close: 'pc-hand-term' });
  await p4.send({ t: 'end', ok: true });
  lap('크롬 없이');
} catch (e) { bad++; console.log('FAIL', e.stack); } finally {
  for (const k of kids) k.kill();
  await c.stop();
  web.close();
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

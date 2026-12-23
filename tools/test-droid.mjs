// 폰 조작 시험: 시험용 엔진 · 중계 · 가짜 폰(phone/ctl 의 앱과 같은 방식으로 붙는다). 설치된 엔진도 진짜 폰도 건드리지 않는다. 창을 띄우지 않는다.
// node tools/test-droid.mjs
import { spawn, spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';

const bin = path.resolve(import.meta.dirname, '../engine/target/release');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pc-droid-'));
const PIPE = '\\\\.\\pipe\\pc-engine-droid', PORT = 7943, HOST = `test.invalid:${PORT}`, LOGIN = 'me@test.invalid';
const env = { ...process.env, PC_PIPE: PIPE, LOCALAPPDATA: tmp, PC_SAVED: path.join(tmp, 'saved'), PC_COMMANDS: path.join(tmp, 'commands') };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : extra); };
fs.mkdirSync(path.join(tmp, 'pc-relay/app'), { recursive: true });
fs.mkdirSync(path.join(tmp, 'commands'));
fs.writeFileSync(path.join(tmp, 'pc-relay/config.json'), JSON.stringify({ port: PORT, host: HOST, login: LOGIN }));
fs.writeFileSync(path.join(tmp, 'policy.toml'), 'ask_window = false\n');
const file = path.join(tmp, 'droid.json');

const kids = [], up = (exe, args) => { const k = spawn(exe, args, { env, stdio: 'ignore', windowsHide: true }); kids.push(k); return k; };
const pc = (...a) => new Promise((done) => {
  const k = spawn(path.join(bin, 'pc.exe'), a, { env, windowsHide: true, cwd: tmp }); let out = '';
  k.stdout.on('data', (d) => (out += d)); k.stderr.on('data', (d) => (out += d)); k.on('close', (code) => done({ code, out: out.trim() }));
});
const go = (...steps) => pc('do', JSON.stringify(steps));

const post = (url, data, extra = {}) => {
  let r;
  const p = new Promise((done) => {
    r = http.request({ host: '127.0.0.1', port: PORT, method: 'POST', path: url, headers: { Host: HOST, 'Tailscale-User-Login': LOGIN, 'X-Pc-Approve': '1', 'Content-Length': data.length, ...extra } }, (res) => {
      const b = []; res.on('data', (d) => b.push(d)); res.on('end', () => done({ status: res.statusCode, body: Buffer.concat(b) })); res.on('error', () => done({ status: 0 }));
    });
    r.on('error', () => done({ status: 0 })); r.end(data);
  });
  p.cut = () => r.destroy();
  return p;
};
const sha = (...p) => { const h = crypto.createHash('sha256'); for (const x of p) h.update(x); return h.digest(); };
const ec = () => crypto.generateKeyPairSync('ec', { namedCurve: 'P-256' });
const spki = (k) => k.publicKey.export({ type: 'spki', format: 'der' }).toString('hex');

/** phone/ctl 의 Link.kt · Crypt.kt 와 같은 일을 한다 */
class Phone {
  constructor(id = ec()) { this.id = id; this.done = []; this.runs = 0; this.on = false; }
  async join(sign = this.id) {
    const mine = ec(), eph = spki(mine);
    const sig = crypto.sign('sha256', Buffer.from('pc-droid\n' + eph), sign.privateKey).toString('hex');
    const r = await post('/api/droid/open', Buffer.from(JSON.stringify({ key: spki(this.id), name: '시험 폰', eph, sig })));
    const j = JSON.parse(r.body.toString());
    if (j.sid) {
      const shared = crypto.diffieHellman({ privateKey: mine.privateKey, publicKey: crypto.createPublicKey({ key: Buffer.from(j.key, 'hex'), type: 'spki', format: 'der' }) });
      const key = (way) => sha(`pc-hand ${way}\n`, shared, sha(`pc-droid ${j.sid} ${j.key}`), eph);
      this.s = { sid: j.sid, up: key('up'), down: key('down'), n: 0 };
    }
    return { status: r.status, ...j };
  }
  static iv(n) { const b = Buffer.alloc(12); b.writeBigUInt64BE(BigInt(n), 4); return b; }
  seal(json, blob = Buffer.alloc(0)) {
    const t = Buffer.from(JSON.stringify(json)), len = Buffer.alloc(4); len.writeUInt32BE(t.length);
    const c = crypto.createCipheriv('aes-256-gcm', this.s.up, Phone.iv(++this.s.n)); c.setAAD(Buffer.from('input'));
    return Buffer.concat([c.update(Buffer.concat([len, t, blob])), c.final(), c.getAuthTag()]);
  }
  open(b) {
    const n = Number(b.readBigUInt64BE(0)), d = crypto.createDecipheriv('aes-256-gcm', this.s.down, Phone.iv(n));
    d.setAAD(Buffer.from('job')); d.setAuthTag(b.subarray(-16));
    return JSON.parse(Buffer.concat([d.update(b.subarray(8, -16)), d.final()]).toString());
  }
  next(json, blob, wait = 20) { const data = this.seal(json, blob); return post(`/api/droid/next?sid=${this.s.sid}&n=${this.s.n}&wait=${wait}`, data); }
  /** 끊길 때까지 시키는 일을 한다 */
  async loop(world) {
    this.on = true;
    let back = [{ about: { name: '시험 폰' } }];
    while (this.on) {
      const p = this.next(...back); this.cur = p;
      const r = await p;
      if (r.status !== 200) { this.end = r.status; break; }
      const j = this.open(r.body);
      if (!j.id) { back = [{}]; continue; }
      try { const v = world.run(j); back = v?.blob ? [{ id: j.id, ok: true, value: v.value }, v.blob] : [{ id: j.id, ok: true, value: v ?? null }]; }
      catch (e) { back = [{ id: j.id, ok: false, error: String(e.message) }]; }
    }
  }
  stop() { this.on = false; this.cur?.cut(); }
}

// 가짜 폰 화면
const JPG = Buffer.from([0xff, 0xd8, 0xff, 0xe0, 1, 2, 3, 0xff, 0xd9]);
const world = {
  at: 'home', log: [], text: { 10: '' }, focus: 0, paid: 0, locked: false, price: '총 결제금액 12,000원', rows: ['우유 1L', '식빵'], next: 100,
  plain: false, off: 0, pushed: [],
  stuck: false, // 밀었다고 답하고 그대로인 앱
  nest: false, // 바깥 틀은 제목만 접고 목록은 안쪽에 있는 앱
  row(n, name, price) { return [{ i: n, p: 1, c: 'LinearLayout', b: [0, 300 + n * 10, 1000, 380 + n * 10], f: this.plain ? 'c' : 'ci' }, { i: n + 1, p: -1, c: 'TextView', t: name, b: [0, 300 + n * 10, 900, 330 + n * 10], f: '' }, { i: n + 2, p: -1, c: 'TextView', t: price, b: [0, 340 + n * 10, 900, 370 + n * 10], f: '' }]; },
  nodes() {
    const edit = (i, h, y, f = '') => ({ i, p: 0, c: 'EditText', h, t: f.includes('P') ? undefined : this.text[i] || undefined, b: [0, y, 1000, y + 80], f: 'cE' + f + (this.focus === i ? 'f' : '') });
    const btn = (i, t, y, f = '') => ({ i, p: 0, c: 'Button', t, b: [0, y, 1000, y + 90], f: 'c' + f });
    const box = { i: 1, c: 'FrameLayout', b: [0, 0, 1000, 2000], f: 'c' };
    const words = (i, t, y) => ({ i, p: 0, c: 'TextView', t, b: [0, y, 1000, y + 40], f: '' });
    if (this.at === 'home') return [box, btn(2, '가게', 100)];
    if (this.at === 'pay') return [box, words(20, '받는 분', 10), words(21, '김철수', 50), words(22, this.price, 100), btn(23, '결제하기', 200), btn(24, '매도주문', 300)];
    if (this.at === 'pin') return [box, words(30, '비밀번호 여섯 자리를 입력하세요', 10), ...Array.from({ length: 10 }, (_, n) => btn(31 + n, String(n), 100 + n * 100))];
    const out = [box, { i: 3, p: 0, c: 'RecyclerView', b: [0, 300, 1000, 1500], f: 'S' }];
    if (this.nest) out[0] = { ...box, i: 4, f: 'S' };
    this.rows.forEach((r, k) => { const at = out.length; out.push(...this.row(40 + k * 10, r, '2,900원').map((n, i) => ({ ...n, p: i ? at : n.p, b: n.b.map((v, q) => (q % 2 ? v - this.off * 60 : v)) }))); });
    return [...out, edit(10, '검색', 10), edit(11, '메모', 100), edit(12, '카드 번호', 200), edit(13, '비밀', 1600, 'P'), btn(14, '주문서로', 1700), { i: 15, p: 0, c: 'ImageButton', v: 'cart', b: [900, 1800, 1000, 1900], f: 'c' }];
  },
  press(i) {
    this.log.push('press ' + i);
    if (i === 2) this.at = 'shop'; else if (i === 14) this.at = 'pay'; else if (i === 23) this.paid++; else if ([10, 11, 12, 13].includes(i)) this.focus = i;
  },
  run(j) {
    this.log.push(j.op);
    const pkg = this.at === 'home' ? 'com.home.test' : this.at === 'approve' ? 'io.github.gazuua.pcapprove' : 'com.shop.test';
    if (j.op === 'state') return { pkg, app: pkg === 'com.shop.test' ? '가게' : '홈', locked: this.locked };
    if (this.locked) throw new Error('폰이 잠겨 있음. 사용자가 풀어야 함');
    if (j.op === 'tree') return this.at === 'approve' ? { w: 1000, h: 2000, pkg, hidden: true } : { w: 1000, h: 2000, pkg, app: pkg === 'com.shop.test' ? '가게' : '홈', title: '', nodes: this.nodes() };
    if (j.op === 'act') return this.press(j.node);
    if (j.op === 'touch') { this.touched = j; const [x, y] = j.path[0], hit = this.nodes().filter((n) => n.f.includes('c') && n.i !== 1 && x >= n.b[0] && x < n.b[2] && y >= n.b[1] && y < n.b[3])[0]; if (hit && j.path.length === 1) this.press(hit.i); return null; }
    if (j.op === 'write') { this.focus = j.node; this.text[j.node] = (j.add ? this.text[j.node] || '' : '') + j.text; return this.text[j.node]; }
    if (j.op === 'type') { this.text[this.focus] = (this.text[this.focus] || '') + j.text; return null; }
    if (j.op === 'key') { this.key = j.key; if (j.key === 'home') this.at = 'home'; if (j.key === 'enter') this.rows = [`${this.text[10]} 가`, `${this.text[10]} 나`]; return null; }
    if (j.op === 'scroll') { this.pushed.push(j.finger ? 'f' : j.node); if (this.nest && j.node === 4) { this.off = j.down && !this.off ? 1 : !j.down && this.off === 1 ? 0 : this.off; return 1; } if (this.nest && !j.down && this.off < 2) return 0; if (j.node !== null && j.node !== (this.at === 'home' ? 1 : 3)) throw new Error('그 요소가 화면에서 사라짐. look을 다시 하세요'); this.scrolled = j; if (this.stuck && !j.finger) return 1; const to = Math.min(Math.max(this.off + (j.down ? 1 : -1), 0), 2), went = to !== this.off; this.off = to; return went || j.finger ? 1 : 0; }
    if (j.op === 'open') { if (!['가게', 'com.shop.test'].includes(j.what)) throw new Error('그런 앱이 없음: ' + j.what); this.at = this.back || 'shop'; this.back = null; this.off = 0; return { pkg: 'com.shop.test', app: '가게' }; }
    if (j.op === 'shot') return { value: { w: 500, h: 1000, scale: 0.5, black: false }, blob: JPG };
    return null;
  },
};
const ref = (o, t) => o.split('\n').find((l) => l.includes(t))?.replace(/^[+~] /, '').split(' ')[0];

const args = ['--pipe', PIPE, '--log', path.join(tmp, 'log'), '--policy', path.join(tmp, 'policy.toml'), '--phone-file', path.join(tmp, 'none.json'), '--droid-file', file];
try {
  up(path.join(bin, 'pc-engine.exe'), args);
  up(path.join(bin, 'pc-relay.exe'), []);
  for (let i = 0; i < 40 && (await pc('status')).code; i++) await sleep(100);
  for (let i = 0; i < 40 && !(await post('/api/x', Buffer.alloc(0))).status; i++) await sleep(100);

  // 등록
  const me = new Phone(), other = new Phone();
  const n = await me.join();
  check('등록 전에는 번호만 받고 안 붙음', n.new && /^\d{8}$/.test(n.digits) && !n.sid, JSON.stringify(n));
  check('등록한 폰이 없으면 목록에 안 나옴', !/^phone/m.test((await pc('look')).out) && (await pc('look', 'phone')).out.includes('등록'));
  fs.copyFileSync(path.join(tmp, 'pc-relay/droid.json'), file); // --droid 가 하는 일
  check('등록했지만 끊긴 폰', (await pc('status')).out.includes('폰 조작 끊김') && (await pc('look')).out.includes('phone [끊김]'));
  check('다른 폰은 못 붙음', (await other.join()).new === true);
  check('서명이 틀리면 거절', (await me.join(other.id)).status === 403);
  check('앱 표시 없으면 거절', (await post('/api/droid/open', Buffer.from('{}'), { 'X-Pc-Approve': '0' })).status === 403);
  const t0 = Date.now(), gone = await pc('look', 'phone');
  check('안 붙어 있으면 까닭을 알려 줌', gone.out.includes('연결돼 있지 않음') && Date.now() - t0 < 8000, gone.out);
  fs.copyFileSync(file, path.join(tmp, 'keep.json'));

  check('등록한 폰은 붙음', (await me.join()).sid?.length === 32);
  let run = me.loop(world);
  await sleep(200);
  check('상태에 보임', (await pc('status')).out.includes('폰 조작 연결됨'), (await pc('status')).out);
  check('목록에 폰이 나옴', (await pc('look')).out.includes('phone "홈" com.home.test'));

  // 읽고 누르기
  let o = (await go({ open: '가게', in: 'phone' })).out;
  console.log(o);
  check('앱을 열면 그 화면이 나옴', o.includes('open: phone "가게" com.shop.test') && /e\d+ item "우유 1L, 2,900원"/.test(o), o);
  check('비밀번호와 카드 칸은 표시만', o.includes('edit "카드 번호" [비밀번호]') && o.includes('edit "비밀" [비밀번호]') && o.includes('button [이름 없음: cart]'), o);
  check('한국어로도 부름, 찾기', (await pc('look', '폰', '--find', '식빵')).out.split('\n').length === 2);
  o = (await go({ set: ref(o, 'edit "검색"'), text: '두유' }, { key: 'enter' })).out;
  check('글을 넣고 Enter, 바뀐 것만 돌려줌', world.key === 'enter' && o.includes('"두유 가, 2,900원"') && o.includes('= "두유"') && !o.includes('주문서로'), o);
  o = (await go({ type: '우유, ', into: 'edit "메모"' }, { type: '빵' })).out;
  check('이어서 치기', world.text[11] === '우유, 빵', o);
  o = (await pc('look', 'phone')).out;
  const card = ref(o, '카드 번호'), before = JSON.stringify(world.text);
  check('비밀번호 칸에는 안 넣음', (await go({ set: card, text: '1234' })).out.includes('직접') && (await go({ type: '1', into: ref(o, '"비밀"') })).out.includes('직접') && JSON.stringify(world.text) === before);
  await go({ click: card });
  check('비밀번호 칸에 초점이 있으면 치지 않음', (await go({ type: '1234' })).out.includes('직접') && (await go({ key: 'backspace' })).out.includes('직접') && JSON.stringify(world.text) === before);
  world.text[12] = '9999888877776666';
  check('카드 칸에 든 글은 안 보임', !(await pc('look', 'phone')).out.includes('9999'));
  o = (await go({ scroll: 'phone', amount: 9 })).out;
  check('밀기', world.scrolled.node === 3 && world.scrolled.down && world.off === 2 && o.includes('2화면. 끝까지 옴'), o);
  o = (await go({ scroll: 'phone', amount: -9 })).out;
  check('맨 위에서는 손가락으로 더 당기지 않음', world.off === 0 && !world.scrolled.finger && o.includes('2화면. 끝까지 옴'), o);
  world.stuck = true;
  o = (await go({ scroll: 'phone', amount: 3 })).out;
  check('밀었다면서 그대로면 손가락으로 밂', world.off === 1 && world.scrolled.finger && /scroll: 1화면$/m.test(o), o);
  world.stuck = false; world.nest = true; world.off = 0; world.pushed = []; await pc('look', 'phone');
  o = (await go({ scroll: 'phone', amount: 6 })).out;
  check('틀이 두 겹이면 바깥 다음에 안쪽', /scroll: 2화면$/m.test(o) && world.pushed.join() === '4,4,3', o + world.pushed);
  world.pushed = [];
  o = (await go({ scroll: 'phone', amount: -6 })).out;
  check('올라갈 때는 안쪽부터', /scroll: 2화면$/m.test(o) && world.pushed.join() === '3,3,4', o + world.pushed);
  world.nest = false; world.off = 0; await pc('look', 'phone');
  world.at = 'home'; await pc('look', 'phone');
  o = (await go({ open: '가게', in: 'phone' }, { scroll: 'phone' })).out;
  check('앱을 바꾼 바로 뒤에도 그 앱의 목록을 밀기', o.includes('2 scroll: 1화면') && world.scrolled.node === 3, o);
  world.plain = true;
  o = (await go({ right: 'item "두유 나, *"' })).out;
  check('줄이 단추로 읽혀도 같은 것으로 찾음', o.includes('길게'), o);
  world.plain = false;
  // 사용자가 폰을 직접 쓴다
  world.at = 'home';
  const texts = JSON.stringify(world.text), n0 = world.log.filter((l) => l.startsWith('press')).length;
  o = (await go({ type: '엉뚱한 곳', in: 'phone' })).out;
  check('보고 난 뒤 앱이 바뀌었으면 치지 않음', o.includes('다른 앱으로 바뀜') && o.includes('phone "홈"') && JSON.stringify(world.text) === texts, o);
  await go({ open: '가게', in: 'phone' }); world.at = 'home';
  o = (await go({ click: 'button "가게"', in: 'phone' })).out;
  check('이름이 맞는 것이 있어도 누르지 않음', o.includes('다른 앱으로 바뀜') && world.log.filter((l) => l.startsWith('press')).length === n0, o);
  await go({ open: '가게', in: 'phone' });
  const item = ref((await pc('look', 'phone')).out, '두유 가');
  world.rows = ['다른 물건', '식빵'];
  const count = world.log.filter((l) => l.startsWith('press')).length;
  o = (await go({ click: item })).out;
  check('같은 칸에 다른 것이 들어왔으면 안 누름', o.includes('화면이 바뀌어') && world.log.filter((l) => l.startsWith('press')).length === count, o);
  o = (await go({ right: 'item "식빵, *"' })).out;
  check('길게 누르기', world.touched.ms === 700 && o.includes('길게'), o);

  // 좌표
  check('찍기 전에는 좌표를 못 씀', (await go({ click: [10, 10], in: 'phone' })).out.includes('shot을 먼저'));
  const s = await pc('shot', 'phone', path.join(tmp, 'a.jpg'));
  check('찍기', s.out.includes('phone 500x1000') && fs.readFileSync(path.join(tmp, 'a.jpg')).equals(JPG), s.out);
  o = (await go({ click: [250, 870], in: 'phone' })).out;
  check('좌표로 누르기', world.at === 'pay' && world.touched.path[0].join() === '500,1740' && o.includes('결제하기'), o);

  // 승인
  o = (await go({ click: [250, 120], in: 'phone' })).out;
  check('좌표로 눌러도 결제는 승인', o.includes('승인 필요') && world.paid === 0, o);
  o = (await go({ click: 'button "결제하기"' })).out;
  check('무엇을 누구에게 얼마인지 보임', o.includes('폰 · 가게') && o.includes('받는 분: 김철수') && o.includes('12,000원'), o);
  let code = o.match(/\[(\w{4})\]/)[1];
  world.back = 'pay'; world.at = 'approve'; // 사용자가 폰에서 승인 앱을 열었다
  check('승인 앱이 떠 있으면 읽지 않음', !(await pc('status')).code && (await pc('look', 'phone')).out.includes('보지도 누르지도'));
  o = (await pc('approve', code, '응 결제해')).out;
  check('승인하면 하던 앱으로 돌아가 한 번만 누름', world.at === 'pay' && world.paid === 1, o);
  code = (await go({ click: 'button "결제하기"' })).out.match(/\[(\w{4})\]/)[1];
  world.price = '총 결제금액 99,000원';
  o = (await pc('approve', code, '응')).out;
  check('금액이 바뀌었으면 다시 물음', o.includes('승인 필요') && o.includes('99,000원') && world.paid === 1, o);
  check('매매 주문은 안 누름', (await go({ click: 'button "매도주문"' })).out.includes('직접 눌러야'));
  world.at = 'pin';
  check('비밀번호 숫자판은 안 누름', (await go({ click: 'button "7"', in: 'phone' })).out.includes('숫자판'));

  // 저장한 명령
  world.at = 'home';
  await go({ open: '가게', in: 'phone' }, { set: 'edit "검색"', text: '우유' }, { key: 'enter' });
  o = (await pc('save')).out.split('\n').slice(-3).join('\n');
  check('해낸 단계가 다시 쓸 수 있는 모양', o === '{"open":"가게","in":"phone"}\n{"set":"edit \\"검색\\"","text":"우유"}\n{"key":"enter"}', o);
  fs.writeFileSync(path.join(tmp, 'c.json'), JSON.stringify({ about: '가게에서 찾기', args: ['물건'], steps: [{ open: '가게', in: 'phone', unless: 'phone "가게"' }, { set: 'edit "검색"', text: '{물건}', in: 'phone' }, { key: 'enter' }, { wait_for: 'item "{물건} 가, *"', wait: 2000 }] }));
  check('저장', (await pc('save', '가게찾기', path.join(tmp, 'c.json'))).code === 0);
  world.at = 'home';
  o = await pc('가게찾기', '콜라');
  check('저장한 명령으로 다시 하기', o.code === 0 && world.rows[0] === '콜라 가', o.out);
  const opens = world.log.filter((l) => l === 'open').length;
  o = await pc('가게찾기', '사이다');
  check('이미 그 앱이면 열기를 건너뜀', o.code === 0 && world.rows[0] === '사이다 가' && world.log.filter((l) => l === 'open').length === opens, o.out);
  check('폰을 볼 때 명령을 알려 줌', (await pc('look', 'phone')).out.includes('저장한 명령: 가게찾기 <물건>'));

  // 잠김 · 끊김
  world.locked = true;
  check('잠겨 있으면 까닭이 전해짐', (await go({ key: 'home', in: 'phone' })).out.includes('잠겨 있음') && (await pc('look')).out.includes('[잠김]'));
  world.locked = false;
  me.stop(); await run;
  const p = me.next({}), job = go({ key: 'home', in: 'phone' });
  const first = me.open((await p).body); // 일을 받았지만 답을 보내기 전에 끊겼다
  const again = me.open((await me.next({})).body);
  check('답을 못 보내고 끊기면 같은 번호로 다시 옴', first.op === 'key' && again.id === first.id && again.op === 'key', JSON.stringify([first, again]));
  const old = me.s, fresh = new Phone(me.id);
  await fresh.join();
  check('새 연결은 첫 말이 와야 바뀜', (await (async () => { me.s = old; const q = me.next({ id: again.id, ok: true, value: null }, undefined, 0); return q; })()).status === 200);
  run = fresh.loop(world);
  check('이어서 됨', (await job).code === 0, (await job).out);
  check('앞의 연결은 끝남', (await me.next({})).status === 410);
  const stuck = go({ key: 'home', in: 'phone' });
  fresh.stop(); await run; world.key = '';
  const q = fresh.next({}); const half = fresh.open((await q).body);
  const back = new Phone(me.id); await back.join(); run = back.loop(world);
  o = (await stuck).out;
  check('하는 중에 폰 앱이 다시 켜지면 두 번 하지 않음', half.id && o.includes('다시 연결됨') && world.key === '', JSON.stringify(half) + o);
  const sealed = await post(`/api/droid/next?sid=${back.s.sid}&n=99999&wait=0`, Buffer.from('가짜'));
  check('잠그지 않은 것은 거절', sealed.status === 410);
  const log = fs.readdirSync(path.join(tmp, 'log')).map((f) => fs.readFileSync(path.join(tmp, 'log', f), 'utf8')).join('');
  check('기록에 남음', log.includes('폰 · com.shop.test') && !log.includes('9999888877776666'));

  // MCP
  const m = spawn(path.join(bin, 'pc.exe'), ['mcp'], { env, windowsHide: true }); let mo = '';
  m.stdout.on('data', (d) => (mo += d));
  m.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'shot', arguments: { target: 'phone' } } }) + '\n');
  for (let i = 0; i < 50 && !mo.includes('\n'); i++) await sleep(100);
  m.kill();
  check('MCP로 찍으면 JPEG', mo.includes('image/jpeg') && mo.includes(JPG.toString('base64')), mo.slice(0, 300));
  back.stop();
} finally {
  for (const k of kids) k.kill();
  await sleep(300);
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

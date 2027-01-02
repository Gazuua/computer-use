// 폰 조작 시험: 시험용 엔진 · 중계 · 가짜 폰(fake-phone.mjs). 설치된 엔진도 진짜 폰도 건드리지 않는다. 창을 띄우지 않는다.
// node tools/test-droid.mjs [묶음 …]   묶음(base photo walk round late)마다 제 엔진과 가짜 폰으로 나란히 돈다. 안 적으면 모두
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { Phone, poster } from './fake-phone.mjs';

const PARTS = ['base', 'photo', 'walk', 'round', 'late'], asked = process.argv.slice(2), part = asked[0] === '--part' ? asked[1] : '';
if (!part) {
  const list = asked.length ? asked : PARTS, odd = list.filter((n) => !PARTS.includes(n));
  if (odd.length) { console.log(`모르는 묶음: ${odd.join(' ')}. 있는 것: ${PARTS.join(' ')}`); process.exit(2); }
  const codes = await Promise.all(list.map((n) => new Promise((done) => {
    const k = spawn(process.execPath, [import.meta.filename, '--part', n], { windowsHide: true }), t = Date.now(); let out = '';
    k.stdout.on('data', (d) => (out += d)); k.stderr.on('data', (d) => (out += d));
    k.on('close', (code) => { console.log(`${out.trim()}\n-- ${n} ${((Date.now() - t) / 1000).toFixed(1)}초`); done(code ?? 1); });
  })));
  process.exit(codes.some(Boolean) ? 1 : 0);
}

const bin = path.resolve(import.meta.dirname, '../engine/target/release'), pics = path.join(import.meta.dirname, 'pics');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pc-droid-'));
const PIPE = '\\\\.\\pipe\\pc-engine-droid-' + part, PORT = 7950 + PARTS.indexOf(part), HOST = `test.invalid:${PORT}`, LOGIN = 'me@test.invalid';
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
const by = (who, ...a) => new Promise((done) => {
  const k = spawn(path.join(bin, 'pc.exe'), a, { env: { ...env, PC_WHO: who }, windowsHide: true, cwd: tmp }); let out = '';
  k.stdout.on('data', (d) => (out += d)); k.stderr.on('data', (d) => (out += d)); k.on('close', (code) => done({ code, out: out.trim() }));
});
const pc = (...a) => by('a', ...a), go = (...steps) => pc('do', JSON.stringify(steps)), other = (...steps) => by('b', 'do', JSON.stringify(steps)); // 세션 a 와 b

const post = poster(PORT, HOST, LOGIN);

// 가짜 폰 화면
const JPG = Buffer.from([0xff, 0xd8, 0xff, 0xe0, 1, 2, 3, 0xff, 0xd9]);
const world = {
  slow: 0, // 폰이 답하는 데 걸리는 시간
  at: 'home', log: [], text: { 10: '' }, focus: 0, paid: 0, locked: false, price: '총 결제금액 12,000원', rows: ['우유 1L', '식빵'], next: 100,
  plain: false, off: 0, pushed: [], shots: 0, sent: 0, black: false, tapped: '',
  stuck: false, // 밀었다고 답하고 그대로인 앱
  nest: false, // 바깥 틀은 제목만 접고 목록은 안쪽에 있는 앱
  row(n, name, price) { return [{ i: n, p: 1, c: 'LinearLayout', b: [0, 300 + n * 10, 1000, 380 + n * 10], f: this.plain ? 'c' : 'ci' }, { i: n + 1, p: -1, c: 'TextView', t: name, b: [0, 300 + n * 10, 900, 330 + n * 10], f: '' }, { i: n + 2, p: -1, c: 'TextView', t: price, b: [0, 340 + n * 10, 900, 370 + n * 10], f: '' }]; },
  bank: '', // 요소를 알려 주지 않는 앱: tools/pics 의 그림만 보인다
  hits: { home: [[590, 677, 906, 803, 'send'], [952, 80, 1016, 139, 'bell'], [870, 2130, 1030, 2290, 'all']], send: [[54, 2070, 1026, 2226, 'paid']], all: [[952, 80, 1016, 139, 'bell'], [40, 2130, 230, 2290, 'home']], pin: [[60, 1500, 1000, 2250, 'digit'], [952, 80, 1016, 139, 'bell']] },
  nodes() {
    if (this.bank) return [{ i: 1, c: 'View', b: [0, 0, 1080, 2316], f: 'c' }];
    const edit = (i, h, y, f = '') => ({ i, p: 0, c: 'EditText', h, t: f.includes('P') ? undefined : this.text[i] || undefined, b: [0, y, 1000, y + 80], f: 'cE' + f + (this.focus === i ? 'f' : '') });
    const btn = (i, t, y, f = '') => ({ i, p: 0, c: 'Button', t, b: [0, y, 1000, y + 90], f: 'c' + f + (this.focus === i ? 'f' : '') });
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
    if (this.bank && this.tour) { const r = this.tour(j); if (r !== undefined) return r; }
    if (this.bank) {
      if (j.op === 'state') return { pkg: 'com.bank.test', app: '시험은행', locked: false };
      if (j.op === 'tree') return { w: 1080, h: 2316, pkg: 'com.bank.test', app: '시험은행', title: '', nodes: this.nodes() };
      if (j.op === 'shot') { if (++this.shots % 3 === 0) throw new Error('화면을 찍지 못함 (3)'); return { value: { w: 1080, h: 2316, scale: 1, black: this.black }, blob: fs.readFileSync(path.join(pics, this.bank + '.jpg')) }; }
      if (j.op === 'touch') {
        const [x, y] = j.path[0], hit = this.hits[this.bank].find((b) => x >= b[0] && y >= b[1] && x < b[2] && y < b[3])?.[4];
        this.tapped = hit || `${x},${y}`;
        if (this.hits[hit]) this.bank = hit; else if (hit === 'paid') this.sent++;
        return null;
      }
    }
    if (j.op === 'state') return { pkg, app: pkg === 'com.shop.test' ? '가게' : '홈', locked: this.locked, paused: this.paused, lent: this.lent };
    if (this.lent) throw new Error('사용자가 폰을 쓰는 중');
    if (this.locked) throw new Error('폰이 잠겨 있음. 사용자가 풀어야 함');
    if (j.op === 'tree' && this.blank > 0) { this.blank--; return { w: 1000, h: 2000, pkg, app: '가게', title: '', nodes: [{ i: 1, c: 'FrameLayout', b: [0, 0, 1000, 2000], f: 'c' }] }; } // 막 뜨는 중
    if (j.op === 'tree' && this.slow > 0) { this.slow--; return { w: 1000, h: 2000, pkg, app: '가게', title: '', nodes: this.nodes().filter((n) => [1, 10, 11].includes(n.i)) }; } // 결과가 오는 중
    if (j.op === 'tree') return this.at === 'approve' ? { w: 1000, h: 2000, pkg, hidden: true } : { w: 1000, h: 2000, pkg, app: pkg === 'com.shop.test' ? '가게' : '홈', title: '', nodes: this.nodes() };
    if (j.op === 'act') return this.press(j.node);
    if (j.op === 'touch') { this.touched = j; const [x, y] = j.path[0], hit = this.nodes().filter((n) => n.f.includes('c') && n.i !== 1 && x >= n.b[0] && x < n.b[2] && y >= n.b[1] && y < n.b[3])[0]; if (hit && j.path.length === 1) this.press(hit.i); return null; }
    if (j.op === 'write') { this.focus = j.node; this.text[j.node] = (j.add ? this.text[j.node] || '' : '') + j.text; return this.text[j.node]; }
    if (j.op === 'type') { this.text[this.focus] = (this.text[this.focus] || '') + j.text; return null; }
    if (j.op === 'key') { this.key = j.key; if (j.key === 'home') this.at = 'home'; if (j.key === 'enter') this.slow = this.lag || 0; if (j.key === 'enter') this.rows = [`${this.text[10]} 가`, `${this.text[10]} 나`]; return null; }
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
  for (let i = 0; i < 40 && (await pc('status')).code; i++) await sleep(100); if ((await pc('status')).code) throw new Error('시험용 엔진이 켜지지 않음');
  for (let i = 0; i < 40 && !(await post('/api/x', Buffer.alloc(0))).status; i++) await sleep(100);

  const did = async (...steps) => { world.tapped = ''; return (await pc('do', JSON.stringify(steps.map((x) => ({ in: 'phone', ...x }))))).out; };
  const poke = async (x) => did({ click: x });
  /** 등록을 마친 가짜 폰 */
  const paired = async () => { const me = new Phone(post); await me.join(); fs.copyFileSync(path.join(tmp, 'pc-relay/droid.json'), file); await me.join(); me.loop(world); await sleep(200); return me; };

  if (part === 'base') {
  // 등록
  const me = new Phone(post), stranger = new Phone(post);
  const n = await me.join();
  check('등록 전에는 번호만 받고 안 붙음', n.new && /^\d{8}$/.test(n.digits) && !n.sid, JSON.stringify(n));
  check('등록한 폰이 없으면 목록에 안 나옴', !/^phone/m.test((await pc('look')).out) && (await pc('look', 'phone')).out.includes('등록'));
  fs.copyFileSync(path.join(tmp, 'pc-relay/droid.json'), file); // --droid 가 하는 일
  check('등록했지만 끊긴 폰', (await pc('status')).out.includes('폰 조작 끊김') && (await pc('look')).out.includes('phone [끊김]'));
  check('다른 폰은 못 붙음', (await stranger.join()).new === true);
  check('서명이 틀리면 거절', (await me.join(stranger.id)).status === 403);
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
  check('앱을 열면 그 화면이 나옴', o.includes('open: phone "가게" com.shop.test') && /p\d+ item "우유 1L, 2,900원"/.test(o), o);
  check('비밀번호와 카드 칸은 표시만', o.includes('edit "카드 번호" [비밀번호]') && o.includes('edit "비밀" [비밀번호]') && o.includes('button [이름 없음: cart]'), o);
  check('한국어로도 부름, 찾기', (await pc('look', '폰', '--find', '식빵')).out.split('\n').length === 2);
  o = (await go({ set: ref(o, 'edit "검색"'), text: '두유' }, { key: 'enter' })).out;
  check('글을 넣고 Enter, 바뀐 것만 돌려줌', world.key === 'enter' && o.includes('"두유 가, 2,900원"') && o.includes('= "두유"') && !o.includes('주문서로'), o);
  world.lag = 3;
  o = (await go({ set: 'edit "검색"', text: '사과' }, { key: 'enter' })).out;
  check('결과가 늦게 와도 올 때까지 기다림', o.includes('"사과 가, 2,900원"') && world.slow === 0, o);
  world.lag = 0;
  world.at = 'home'; world.blank = 3; world.log = [];
  o = (await go({ open: '가게', in: 'phone' })).out;
  check('막 뜨는 중이면 사진을 찍지 않고 기다림', o.includes('"사과 가, 2,900원"') && !o.includes('사진에서 읽음') && !world.log.includes('shot'), o + world.log);
  world.at = 'home'; world.blank = 9999; world.log = [];
  o = (await go({ open: '가게', in: 'phone' })).out;
  check('끝내 비어 있으면 사진에서 읽음', world.log.includes('shot'), o);
  world.log = []; let t1 = Date.now();
  await pc('look', 'phone');
  check('비어 있던 앱은 다음부터 바로 사진으로', world.log.includes('shot') && Date.now() - t1 < 1500, Date.now() - t1);
  world.blank = 0; world.rows = ['두유 가', '두유 나']; world.text[10] = '두유'; await pc('look', 'phone');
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
  const once = async () => { world.off = 1; world.pushed = []; await pc('look', 'phone'); const r = await go({ scroll: 'phone', amount: 3 }); return /scroll: 1화면$/m.test(r.out) && world.pushed.join(); };
  const twice = [await once(), await once()];
  check('움직였던 목록부터 밂', twice.join('|') === '4,3|3', twice);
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
  for (const [name, s] of [['길게 누르기', { right: 'button "결제하기"' }], ['끌기', { drag: 'button "결제하기"', to: 'button "결제하기"' }], ['두 번 누르기', { double: 'button "결제하기"' }]]) {
    const n = world.log.length;
    o = (await go(s)).out;
    check(`${name}도 승인`, o.includes('승인 필요') && !world.log.slice(n).some((l) => ['touch', 'act'].includes(l)), o);
  }
  world.focus = 23; world.key = '';
  o = (await go({ key: 'enter', in: 'phone' })).out;
  check('초점이 결제 단추에 있으면 Enter도 승인', o.includes('승인 필요') && world.key === '', o);
  world.focus = 0;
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

  // PC와 폰을 함께
  world.at = 'shop'; world.focus = 10; world.text[10] = ''; await pc('look', 'phone');
  let began = Date.now();
  const long = other({ wait: 2500 });
  await sleep(150);
  o = await go({ type: '가', in: 'phone' });
  check('PC가 바쁜 동안에도 폰은 바로 함', o.code === 0 && Date.now() - began < 2000 && world.text[10] === '가', o.out);
  check('PC에서 하던 것도 끝까지', (await long).out.includes('1 wait: 2500ms'), (await long).out);
  world.slow = 1200; began = Date.now();
  const tap = go({ key: 'back', in: 'phone' });
  await sleep(200);
  o = (await by('b', 'look')).out;
  check('폰이 바쁘면 목록은 기다리지 않음', o.includes('phone [조작 중]') && Date.now() - began < 1200, o);
  check('폰에서 하던 것도 끝까지', (await tap).code === 0, (await tap).out);
  world.slow = 0;
  o = (await other({ type: '남의 글' })).out;
  check('다른 세션이 쓰던 폰에 치지 않음', o.includes('어느 창인지') && world.text[10] === '가', o);
  await go({ type: '나' });
  check('그 세션은 이어서 폰에 침', world.text[10] === '가나', world.text[10]);
  await other({ key: 'home', in: 'phone' });
  o = (await go({ type: '다' })).out;
  check('다른 세션이 앱을 바꿨으면 멈춤', o.includes('다른 앱으로 바뀜') && world.text[10] === '가나', o);
  world.at = 'home';
  o = (await go({ wait: 1 }, { open: '가게', in: 'phone' }, { set: 'edit "검색"', text: '두유' }, { open: '없는 앱', in: 'phone' }, { wait: 1, in: 'w1' })).out;
  check('섞인 묶음은 차례대로, 번호는 이어서', /^1 wait: /m.test(o) && /^2 open: phone "가게"/m.test(o) && /^3 set: /m.test(o) && /^4 open 실패/m.test(o) && o.includes('그 뒤 PC의 1개도 실행하지 않음'), o);
  world.at = 'pay'; world.back = 'pay'; world.price = '총 결제금액 12,000원';
  await pc('look', 'phone');
  code = (await go({ click: 'button "결제하기"' })).out.match(/\[(\w{4})\]/)[1];
  await other({ wait: 10, in: 'w1' });
  const paid = world.paid, waiter = pc('wait', code);
  o = (await by('b', 'approve', code, '응')).out;
  check('PC를 조작해도 폰의 승인은 살아 있음', world.paid === paid + 1 && (await waiter).code === 0, o);
  code = (await go({ click: 'button "결제하기"' })).out.match(/\[(\w{4})\]/)[1];
  await other({ key: 'back', in: 'phone' });
  check('폰을 조작하면 폰의 승인은 취소', (await pc('approve', code, '응')).code !== 0 && world.paid === paid + 1);
  world.back = null;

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

  // 「폰 쓰기」
  world.lent = true;
  const was = world.at, from = world.log.length;
  o = (await go({ key: 'home', in: 'phone' }, { open: '가게', in: 'phone' })).out;
  check('사용자가 폰을 쓰는 동안은 첫 단계에서 멈추고 기다리는 법을 알려 줌', o.includes('1 key 실패: 사용자가 폰을 쓰는 중') && o.includes('code "phone"'), o);
  check('거절당하면 남은 단계를 보내지 않음', !world.log.slice(from).includes('open') && world.at === was, world.log.slice(from));
  check('보거나 찍으려 해도 같은 답', (await pc('shot', 'phone')).out.includes('code "phone"') && (await pc('look', 'phone')).out.includes('code "phone"'));
  check('목록에 사용자가 쓰는 중으로 보임', /^phone .*\[사용자가 쓰는 중\]/m.test((await pc('look')).out), (await pc('look')).out);
  o = await pc('wait', 'phone', '1');
  check('아직이면 아직이라고 함', o.code !== 0 && o.out.includes('아직 사용자가 폰을 쓰는 중'), o.out);
  const until = pc('wait', 'phone'); await sleep(300); world.lent = false; o = await until;
  check('「PC 이어서」를 누르면 기다림이 끝나고 앞의 앱을 알려 줌', o.code === 0 && o.out.includes('폰을 쓸 수 있음') && o.out.includes('"가게"'), o.out);
  world.lent = true;
  const halt = pc('wait', 'phone'); await sleep(300); Object.assign(world, { lent: false, paused: true }); o = await halt;
  check('쓰다가 멈추면 기다림도 끝남', o.code !== 0 && o.out.includes('사용자가 폰에서 멈춤'), o.out);
  world.paused = false;
  check('돌려받으면 이어서 됨', (await go({ key: 'home', in: 'phone' })).code === 0 && world.at === 'home');

  // 잠김 · 끊김
  world.locked = true;
  check('잠겨 있으면 까닭이 전해짐', (await go({ key: 'home', in: 'phone' })).out.includes('잠겨 있음') && (await pc('look')).out.includes('[잠김]'));
  world.locked = false;
  me.stop(); await run;
  const p = me.next({}), job = go({ key: 'home', in: 'phone' });
  const first = me.open((await p).body); // 일을 받았지만 답을 보내기 전에 끊겼다
  const again = me.open((await me.next({})).body);
  check('답을 못 보내고 끊기면 같은 번호로 다시 옴', first.op === 'key' && again.id === first.id && again.op === 'key', JSON.stringify([first, again]));
  const old = me.s, fresh = new Phone(post, me.id);
  await fresh.join();
  check('새 연결은 첫 말이 와야 바뀜', (await (async () => { me.s = old; const q = me.next({ id: again.id, ok: true, value: null }, undefined, 0); return q; })()).status === 200);
  run = fresh.loop(world);
  check('이어서 됨', (await job).code === 0, (await job).out);
  check('앞의 연결은 끝남', (await me.next({})).status === 410);
  const stuck = go({ key: 'home', in: 'phone' });
  fresh.stop(); await run; world.key = '';
  const q = fresh.next({}); const half = fresh.open((await q).body);
  const back = new Phone(post, me.id); await back.join(); run = back.loop(world);
  o = (await stuck).out;
  check('하는 중에 폰 앱이 다시 켜지면 두 번 하지 않음', half.id && o.includes('다시 연결됨') && world.key === '', JSON.stringify(half) + o);
  const sealed = await post(`/api/droid/next?sid=${back.s.sid}&n=99999&wait=0`, Buffer.from('가짜'));
  check('잠그지 않은 것은 거절', sealed.status === 410);
  const log = fs.readdirSync(path.join(tmp, 'log')).map((f) => fs.readFileSync(path.join(tmp, 'log', f), 'utf8')).join('');
  check('기록에 남음', log.includes('폰 · com.shop.test') && !log.includes('9999888877776666'));

  check('승인 앱은 열지 않고 새 버전 받는 길을 알림', await (async () => { const r = await pc('do', JSON.stringify([{ open: 'PC 승인', in: 'phone' }])); return r.code !== 0 && r.out.includes('pc app'); })());

  // MCP
  const m = spawn(path.join(bin, 'pc.exe'), ['mcp'], { env, windowsHide: true }); let mo = '';
  m.stdout.on('data', (d) => (mo += d));
  m.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'shot', arguments: { target: 'phone' } } }) + '\n');
  for (let i = 0; i < 50 && !mo.includes('\n'); i++) await sleep(100);
  m.kill();
  check('MCP로 찍으면 JPEG', mo.includes('image/jpeg') && mo.includes(JPG.toString('base64')), mo.slice(0, 300));

  back.stop();
  // 걸어 두면 폰 앱은 시킬 일이 생길 때까지 이어진 줄 모른다
  const last = new Phone(post, me.id); await last.join();
  const t5 = Date.now(), quick = await last.next({ about: { name: '시험 폰' } }, undefined, 0);
  check('다시 붙은 폰의 첫 요청에는 바로 답함', quick.status === 200 && !last.open(quick.body).id && Date.now() - t5 < 1000, `${quick.status} ${Date.now() - t5}ms`);
  }

  // 요소를 알려 주지 않는 앱: 사진에서 읽는다
  if (part === 'photo') {
  let o;
  const me = await paired();
  world.bank = 'home';
  o = (await pc('look', 'phone')).out;
  check('사진에서 글과 아이콘을 읽음', o.includes('[사진에서 읽음]') && o.includes('text "가져오기"') && o.includes('text "512,340원"') && o.includes('image [이름 없음: 가로 90% 세로 5%]'), o);
  const again = (await pc('look', 'phone')).out;
  check('다시 봐도 같은 번호', again === o, again);
  o = await poke('text "이체하기"');
  const jump = o.match(/\[(\w{4})\]/)?.[1];
  check('잘못 읽히는 「이체하기」도 바른 이름으로 승인을 물음', !!jump && o.includes('이체하기') && o.includes('사진에서 읽음') && !world.tapped, o);
  await pc('shot', 'phone', path.join(tmp, 'b.jpg'));
  o = await poke([620, 780]);
  check('좌표로 단추의 빈 곳을 눌러도 승인을 물음', o.includes('승인 필요') && !world.tapped, o);
  o = await poke([330, 690]);
  check('옆 단추는 그냥 눌림', !o.includes('승인 필요') && world.tapped === '330,690', o);
  o = await did({ click: [984, 110], as: '알림' });
  check('이름 없는 아이콘을 누르며 이름을 붙임', world.tapped === 'bell' && o.includes('image "알림"'), o);
  o = await did({ click: 'text "전체"' }, { click: 'image "알림"' });
  check('다른 화면에서도 그 이름으로 찾음', world.bank === 'all' && world.tapped === 'bell', o);
  o = await did({ hover: 'image "알림"', as: '종' });
  check('누르지 않고 이름만 바꿈', !world.tapped && o.includes('image "종"') && !o.includes('image "알림"'), o);
  world.bank = 'pin';
  o = await poke('text "7"');
  const o2 = await poke([720, 1970]);
  check('비밀번호 자판은 누르지 않음', o.includes('직접 눌러야') && o2.includes('직접 눌러야') && !world.tapped, o + o2);
  world.bank = 'send';
  o = await poke('text "이체하기"');
  const pay = o.match(/\[(\w{4})\]/)?.[1];
  check('이체 승인에 받는 사람과 금액이 나옴', o.includes('김철수') && o.includes('50,000원') && o.includes('500원') && world.sent === 0, o);
  o = (await pc('approve', pay, '응')).out;
  check('승인하면 한 번만 눌림', world.sent === 1 && world.tapped === 'paid', o);
  world.black = true;
  o = (await pc('look', 'phone')).out;
  check('찍기를 막은 앱은 까닭을 알리고 누르지 않음', o.includes('찍기를 막음') && (await poke([540, 2150])).includes('볼 수 없음') && world.sent === 1, o);
  world.black = false;
  check('이름은 앱마다 파일로 남음', fs.readdirSync(path.join(tmp, 'icons')).join() === 'com.bank.test.json');
  me.stop();
  }

  // 되풀이: 목록의 것을 하나씩 눌러 들어갔다 나온다
  if (['walk', 'round', 'late'].includes(part)) {
  let o;
  const me = await paired();
  const walk = { each: 'text "*원"', beside: 'text "값이 내렸어요"', except: 'text "단추 세트"', on: 'text "장보기 목록"', clear: 'text "확인"', repeat: [{ wait: 50 }] };
  const trip = () => ({ got: [], taps: [], opened: 0, backs: 0, away: '' });
  let at = trip();
  const inside = (p, [x, y, x2, y2]) => p[0] >= x && p[0] < x2 && p[1] >= y && p[1] < y2;
  const spots = { cart: [[738, 600, 972, 702, 'ride'], [738, 1209, 972, 1311, 'button'], [738, 1818, 972, 1920, 'apple']], cart2: [[738, 1209, 972, 1311, 'bag']], got: [[144, 1038, 936, 1194, 'ok']] };
  world.tour = (j) => {
    if (at.away) {
      if (j.op === 'state') return { pkg: at.away, app: '다른 앱', locked: false };
      if (j.op === 'tree') return { w: 1080, h: 2316, pkg: at.away, app: '다른 앱', title: '', nodes: [{ i: 1, c: 'TextView', t: '다른 앱의 1원', b: [0, 100, 1000, 200], f: 'c' }] };
      if (j.op === 'open') { at.opened++; at.away = ''; return { app: '시험은행', pkg: 'com.bank.test' }; }
      if (j.op === 'key') { at.backs++; if (!at.stay) at.away = ''; return null; }
    }
    if (j.op === 'touch') {
      const hit = (spots[world.bank] || []).find((b) => inside(j.path[0], b))?.[4] || `${world.bank} ${j.path[0]}`;
      at.taps.push(hit);
      if (hit === 'apple') { at.got.push(hit); world.bank = 'visit'; } else if (hit === 'bag') { at.got.push(hit); at.away = 'com.shop.test'; } else if (hit === 'ok') world.bank = 'cart';
      return null;
    }
    if (j.op === 'key') { at.backs++; if (world.bank === 'visit') world.bank = 'got'; return null; }
    if (j.op === 'scroll') { if (world.bank === 'cart') world.bank = j.down ? 'cart2' : 'cart'; return 1; }
  };
  const flat = world.tour;
  if (part === 'walk') {
  world.bank = 'cart';
  const t1 = Date.now();
  o = await did(walk);
  console.log(o.split('\n')[0], `${Date.now() - t1}ms`);
  check('받을 것만 하나씩 들어갔다 나옴', at.got.join() === 'apple,bag' && at.taps.join() === 'apple,ok,bag' && at.backs === 2 && at.opened === 0 && o.includes('2개') && o.includes('더 없음'), JSON.stringify(at) + o);
  world.bank = 'cart2'; at = { ...trip(), stay: true }; await pc('look', 'phone');
  o = await did(walk);
  check('뒤로가 안 먹는 앱에서는 하던 앱을 열어 돌아옴', at.taps.join() === 'bag' && at.backs >= 2 && at.backs <= 3 && at.opened === 1 && o.includes('1개'), JSON.stringify(at) + o);
  // 다른 앱이 뜨는 동안에는 앞에 있는 앱의 이름이 비어 있고, 그때의 「뒤로」는 하던 앱이 받는다
  let blur = 0, lost = 0;
  world.tour = (j) => {
    if (blur && Date.now() < blur) {
      if (j.op === 'state') return { pkg: '', app: '', locked: false };
      if (j.op === 'key') { lost++; at.away = ''; world.bank = 'home'; return null; }
    }
    const r = flat(j); if (j.op === 'touch' && at.away) blur = Date.now() + 900; return r;
  };
  world.bank = 'cart2'; at = trip(); await pc('look', 'phone');
  o = await did(walk);
  check('다른 앱이 뜨는 중에는 뒤로를 누르지 않고 기다림', !lost && at.backs === 1 && world.bank === 'cart2' && o.includes('1개') && o.includes('더 없음'), JSON.stringify({ ...at, lost }) + o);
  // 「뒤로」가 늦게 듣는다. 그새 또 누르면 하던 앱이 받아 목록에서 나간다
  let leaving = 0;
  world.tour = (j) => {
    if (leaving && Date.now() > leaving) { at.away = ''; leaving = 0; }
    if (j.op === 'key' && at.away) { at.backs++; leaving ||= Date.now() + 1300; return null; }
    return flat(j);
  };
  world.bank = 'cart2'; at = trip(); await pc('look', 'phone');
  o = await did(walk);
  check('뒤로가 늦게 들어도 한 번만 누름', at.taps.join() === 'bag' && at.backs === 1 && !at.opened && o.includes('1개') && o.includes('더 없음'), JSON.stringify(at) + o);
  // 누른 앱이 늦게 떠서, 다음 것을 찾는 중에 목록을 덮는다
  let slow = '';
  world.tour = (j) => {
    if (j.op === 'touch' && world.bank === 'cart') { at.taps.push(spots.cart.find((b) => inside(j.path[0], b))?.[4]); slow = 'com.shop.test'; return null; }
    if (j.op === 'scroll' && slow) { at.away = slow; slow = ''; world.bank = 'cart2'; return 1; }
    return flat(j);
  };
  world.bank = 'cart'; at = trip(); await pc('look', 'phone');
  o = await did(walk);
  check('늦게 뜬 앱이 목록을 덮어도 돌아와서 마저 봄', at.taps.join() === 'apple,bag' && at.backs === 2 && !at.away && o.includes('2개') && o.includes('더 없음'), JSON.stringify(at) + o);
  world.tour = (j) => { if (j.op === 'scroll' && world.bank === 'cart2') { world.bank = 'visit'; return 1; } return flat(j); };
  world.bank = 'cart'; at = trip();
  o = await did(walk);
  check('목록을 지나쳐 on이 안 보이면 끝으로 봄', at.taps.join() === 'apple,ok,bag' && world.bank === 'visit' && o.includes('2개') && o.includes('더 없음'), JSON.stringify(at) + o);
  } else if (part === 'round') {
  // 한 걸음 돌아왔더니 목록이 아니라 앱의 첫 화면이다. 거기서 또 「뒤로」를 누르면 앱에서 나간다
  world.tour = (j) => {
    if (j.op === 'key' && world.bank === 'visit') { at.backs++; world.bank = 'home'; return null; }
    if (j.op === 'key' && world.bank === 'home') { at.backs++; at.away = 'com.sec.android.app.launcher'; return null; }
    if (j.op === 'touch' && world.bank === 'home') { at.taps.push('in'); world.bank = 'got'; return null; }
    return flat(j);
  };
  world.bank = 'cart'; at = trip(); await pc('look', 'phone');
  o = await did({ ...walk, via: [{ click: 'text "가져오기"', if: 'text "가져오기"', unless: 'text "장보기 목록"' }] });
  const back = [at, o];
  // 첫 화면에도 목록과 같은 말이 있다. 다시 들어가는 길에는 되풀이도 넣을 수 있다
  world.bank = 'cart'; at = trip(); await pc('look', 'phone');
  o = await did({ ...walk, on: ['text "장보기 목록"', 'text "가져오기"'], not_on: 'text "가져오기"', via: [{ repeat: [{ click: 'text "가져오기"', unless: 'text "장보기 목록"' }], until: ['text "확인"', 'text "장보기 목록"'], max: 2, if: 'text "가져오기"' }] });
  check('같은 말이 있는 다른 화면을 목록으로 보지 않음', at.got.join() === 'apple,bag' && at.taps.join() === 'apple,in,ok,bag' && !at.away && o.includes('2개') && o.includes('더 없음'), JSON.stringify(at) + o);
  [at, o] = back;
  check('앱의 첫 화면까지 나왔으면 아는 길로 다시 들어감', at.got.join() === 'apple,bag' && at.taps.join() === 'apple,in,ok,bag' && !at.away && o.includes('2개') && o.includes('더 없음'), JSON.stringify(at) + o);
  world.tour = (j) => { if (j.op === 'key' && world.bank === 'visit') return null; return flat(j); };
  world.bank = 'cart'; at = trip(); await pc('look', 'phone');
  o = await did(walk);
  check('못 돌아오면 멈추고 그때까지 누른 것을 알림', at.taps.join() === 'apple' && o.includes('repeat 실패') && o.includes('그 전에 누른 것 1개 (값이 내렸어요 반값 사과 상자 200원)'), JSON.stringify(at) + o);
  world.tour = flat; world.bank = 'visit'; at = trip(); await pc('look', 'phone');
  o = await did({ repeat: [{ wait: 1 }], clear: 'text "확인"', until: 'text "없는 글"', max: 5 });
  check('닫히지 않는 단추를 계속 누르지 않음', at.taps.length <= 4 && o.includes('닫히지 않음'), JSON.stringify(at) + o);
  world.bank = 'cart2'; at = trip(); await pc('look', 'phone');
  o = await did({ repeat: [{ click: 'text "300원"' }], on: 'text "장보기 목록"', until: 'button "다른 앱의 1원"', max: 3 });
  check('끝난 화면이면 on이 없어도 되돌아가지 않음', at.taps.join() === 'bag' && !at.opened && !at.backs && o.includes('1번 하고 끝남'), JSON.stringify(at) + o);
  at = trip(); world.bank = 'home'; await pc('look', 'phone');
  o = await did(walk);
  check('정한 화면이 아니면 금액이 있어도 안 누름', !at.taps.length && !at.backs && o.includes('화면이 아니라서') && o.includes('실패'), JSON.stringify(at) + o);
  world.bank = 'cart'; at = trip();
  o = await did({ ...walk, max: 1 });
  check('max까지만 하고 목록으로 돌아와 있음', at.taps.join() === 'apple,ok' && world.bank === 'cart' && o.includes('max까지만'), JSON.stringify(at) + o);
  world.bank = 'cart'; at = trip();
  const tour = world.tour;
  world.tour = (j) => { if (j.op === 'touch') { at.taps.push('x'); at.away = 'com.sec.android.app.launcher'; return null; } return tour(j); };
  o = await did(walk);
  check('사용자가 홈으로 나가면 되돌리지 않고 멈춤', at.taps.length === 1 && !at.opened && o.includes('사용자가'), JSON.stringify(at) + o);
  world.tour = tour; world.bank = 'send'; at = trip(); await pc('look', 'phone');
  o = await did({ repeat: [{ click: 'text "이체하기"' }], max: 3 });
  check('되풀이 안에서 승인이 필요하면 누르지 않고 멈춤', !at.taps.length && o.includes('승인이 필요한') && !/\[\w{4}\]/.test(o), JSON.stringify(at) + o);

  } else {
  world.bank = 'home';
  // 누를 것을 찾은 다음에야 뜨는 창 (앱을 그날 처음 열면 나오는 광고)
  const late = { reads: 0, shut: 0, in: false }, node = (i, t, y) => ({ i, p: 1, c: 'Button', t, b: [0, y, 1000, y + 90], f: 'c' });
  world.tour = (j) => {
    if (j.op === 'state') return { pkg: 'com.event.test', app: '행사', locked: false };
    if (j.op === 'tree') {
      const over = !late.in && !late.shut && ++late.reads > 1;
      return { w: 1000, h: 2000, pkg: 'com.event.test', app: '행사', title: '', nodes: [{ i: 1, c: 'FrameLayout', b: [0, 0, 1000, 2000], f: '' }, node(5, '내 정보', 100), ...(late.in ? [node(4, '응모하기', 900), node(3, '닫기', 1800)] : over ? [node(3, '닫기', 1800)] : [node(2, '행사 보기', 900)])] };
    }
    if (j.op === 'act') { if (j.node === 3) late.shut++; if (j.node === 2) late.in = true; return null; }
  };
  await pc('look', 'phone'); await sleep(400); late.reads = 0; // 방금 읽은 것을 다시 쓰지 않게 쉰다
  const t3 = Date.now();
  o = await did({ repeat: [{ click: 'button "행사 보기"', if: 'button "행사 보기"' }, { wait: 50 }], clear: 'button "닫기"', until: 'button "응모하기"', max: 4, wait: 1000 });
  check('찾는 동안 늦게 뜬 창도 닫고 누름', late.in && late.shut === 1 && o.includes('번 하고 끝남') && Date.now() - t3 < 5000, JSON.stringify(late) + o);
  world.tour = null;

  // 그날그날 다른 금액을 더해 화면의 숫자판으로 누른다
  const safe = { at: 'list', rows: [], typed: '', lose: 0, sent: [] };
  const say = (i, t, x, y, f = '') => ({ i, p: 0, c: f ? 'Button' : 'TextView', t, b: [x, y, x + 300, y + 60], f });
  const digit = (k) => [100 + (k % 3) * 300, 900 + Math.floor(k / 3) * 150], cells = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '00', '0', '지움'];
  world.tour = (j) => {
    if (j.op === 'state') return { pkg: 'com.coin.test', app: '저금통', locked: false };
    if (j.op === 'tree') return { w: 1000, h: 2000, pkg: 'com.coin.test', app: '저금통', title: '', nodes: [{ i: 1, c: 'FrameLayout', b: [0, 0, 1000, 2000], f: '' }, ...(safe.at === 'list'
      ? [say(2, '꺼내기', 0, 100, 'c'), ...safe.rows.flatMap(([a, b], k) => [say(20 + k * 2, a, 0, 300 + k * 150), say(21 + k * 2, b, 600, 300 + k * 150)])]
      : [say(3, safe.typed ? Number(safe.typed).toLocaleString('ko-KR') + '원' : '얼마를 꺼낼까요?', 0, 300), ...cells.map((c, k) => say(50 + k, c, ...digit(k), 'c')), say(4, '확인', 0, 1700, 'c')])] };
    if (j.op === 'act') { if (j.node === 2) { safe.at = 'pad'; safe.typed = ''; } if (j.node === 4) { safe.sent.push(safe.typed); safe.at = 'list'; safe.rows.unshift(['꺼냄', '-1원']); } return null; }
    if (j.op === 'touch') { const [x, y] = j.path[0], k = cells.findIndex((_, k) => { const [a, b] = digit(k); return x >= a && x < a + 300 && y >= b && y < b + 60; }); if (safe.lose && !--safe.lose) return null; if (k >= 0) safe.typed += cells[k]; return null; }
  };
  const take = [{ sum: 'text "+*원"', beside: 'text "용돈"', until: 'text "꺼냄"', max: 5000, else: '꺼낼 것이 없음' }, { click: 'button "꺼내기"' }, { dial: true }, { click: 'button "확인"' }];
  const fresh = async (rows, lose = 0) => { Object.assign(safe, { at: 'list', rows, typed: '', lose, sent: [] }); await sleep(400); await pc('look', 'phone'); return did(...take); };
  o = await fresh([['용돈', '+1,099원'], ['세뱃돈', '+50,000원'], ['용돈', '+200원'], ['꺼냄', '-500원'], ['용돈', '+500원']]);
  check('마지막으로 꺼낸 뒤의 용돈만 더해 누름', safe.sent.join() === '1299' && o.includes('3 dial: 1,299원 누름'), JSON.stringify(safe) + o);
  o = await did(...take);
  check('다시 돌려도 두 번 꺼내지 않음', safe.sent.length === 1 && o.includes('1 stop 끝냄: 꺼낼 것이 없음'), JSON.stringify(safe) + o);
  o = await fresh([['용돈', '+5,001원'], ['꺼냄', '-500원']]);
  check('정해 둔 금액보다 많으면 멈춤', !safe.sent.length && safe.at === 'list' && o.includes('sum 실패') && o.includes('5,000원보다 많아'), JSON.stringify(safe) + o);
  o = await fresh([['용돈', '+1,099원'], ['꺼냄', '-500원']], 2);
  check('숫자 하나가 빠지면 확인을 누르지 않음', !safe.sent.length && safe.typed === '199' && o.includes('dial 실패') && o.includes('화면에는 199원'), JSON.stringify(safe) + o);
  world.tour = null;

  // 줄마다 단추가 있는 목록. 하고 오면 단추가 「참여 완료」로 바뀐다
  const list = { rows: [], in: 0, went: [], band: 0, hides: -1 };
  const line = (i, t, x, y, f = '') => ({ i, p: 1, c: f ? 'Button' : 'TextView', t, b: [x, y, x + 300, y + 60], f });
  world.tour = (j) => {
    if (j.op === 'state') return { pkg: 'com.event.test', app: '행사', locked: false };
    if (j.op === 'tree') return { w: 1000, h: 2000, pkg: 'com.event.test', app: '행사', title: '', nodes: [{ i: 1, c: 'FrameLayout', b: [0, 0, 1000, 2000], f: '' }, ...(list.in ? [line(90, '상품 안내', 0, 300)] : [line(2, '오늘의 목록', 0, 50), ...list.rows.flatMap((r, k) => [line(10 + k * 2, r, 0, 300 + k * 200), line(11 + k * 2, list.went.includes(k) ? '참여 완료' : k === list.hides && Date.now() < list.band ? '원' : '2원', 600, 300 + k * 200, 'c')])])] };
    if (j.op === 'act') { const k = (j.node - 11) / 2; list.went.push(k); list.in = 1; return null; }
    if (j.op === 'key') { list.in = 0; list.band = Date.now() + 4500; return null; }
    if (j.op === 'scroll') return 0;
  };
  const visit = { each: 'button "2원"', on: 'text "오늘의 목록"', repeat: [{ wait: 50 }] };
  list.rows = ['오늘의 특가', '할인 쿠폰', '오늘의 특가']; await pc('look', 'phone'); await sleep(400);
  o = await did(visit);
  check('이름이 같아도 다른 것이면 마저 누름', list.went.join() === '0,1,2' && o.includes('3개'), JSON.stringify(list) + o);
  Object.assign(list, { rows: ['광고 보기', '첫째', '둘째', '셋째'], went: [], in: 0 }); await pc('look', 'phone'); await sleep(400);
  o = await did({ ...visit, below: 'text "광고 보기"', within: 25 });
  check('정한 줄 아래 그만큼만 누름', list.went.join() === '1,2' && o.includes('2개'), JSON.stringify(list) + o);
  o = await did({ ...visit, below: 'text "광고 보기"', within: 25 });
  check('다시 돌려도 그 아래 것까지 내려가지 않음', list.went.join() === '1,2' && o.includes('더 없음'), JSON.stringify(list) + o);
  Object.assign(list, { rows: ['첫째', '둘째'], went: [], in: 0, hides: 1 }); await pc('look', 'phone'); await sleep(400);
  o = await did(visit);
  check('돌아온 화면에 잠깐 뜬 띠가 단추를 가려도 마저 누름', list.went.join() === '0,1' && o.includes('2개'), JSON.stringify(list) + o);
  // 여러 번 이어 뜨는 창
  const chain = ['선물 열기', '하나만 받을래요', '새 상자 받기', '나중에', '시작!']; let link = 0;
  world.tour = (j) => {
    if (j.op === 'state') return { pkg: 'com.event.test', app: '행사', locked: false };
    if (j.op === 'tree') return { w: 1000, h: 2000, pkg: 'com.event.test', app: '행사', title: '', nodes: [{ i: 1, c: 'FrameLayout', b: [0, 0, 1000, 2000], f: '' }, link < chain.length ? node(200 + link, chain[link], 1500) : node(2, '첫 화면', 900)] };
    if (j.op === 'act') { if (j.node >= 200) link++; return null; }
  };
  await pc('look', 'phone'); await sleep(400);
  o = await did({ repeat: [{ wait: 50 }], clear: chain.map((c) => `button "${c}"`), until: 'button "첫 화면"', max: 1, wait: 1000 });
  check('이어 뜨는 창을 차례로 닫음', link === 5 && o.includes('번 하고 끝남'), link + o);
  world.tour = null;

  // 누른 뒤 새 화면이 늦게 온다. 그동안은 앞의 화면이 그대로 보인다
  let came = 0, joined = 0;
  world.tour = (j) => {
    if (j.op === 'state') return { pkg: 'com.event.test', app: '행사', locked: false };
    if (j.op === 'tree') return { w: 1000, h: 2000, pkg: 'com.event.test', app: '행사', title: '', nodes: [{ i: 1, c: 'FrameLayout', b: [0, 0, 1000, 2000], f: '' }, came && Date.now() > came ? node(4, '응모하기', 900) : node(2, '행사 보기', 900)] };
    if (j.op === 'act') { if (j.node === 2) came ||= Date.now() + 900; if (j.node === 4) joined++; return null; }
  };
  await pc('look', 'phone'); await sleep(400);
  o = await did({ click: 'button "행사 보기"' }, { click: 'button "응모하기"', if: 'button "응모하기"' });
  check('새 화면이 늦게 와도 없다고 하지 않음', joined === 1 && !o.includes('건너뜀'), joined + o);
  await sleep(1800); // 눌러도 바뀌지 않는 화면인 것을 알 때까지
  const t4 = Date.now();
  o = await did({ click: 'button "행사 보기"', if: 'button "행사 보기"' });
  check('멎은 화면에서는 바로 없다고 함', o.includes('없어서 건너뜀') && +o.match(/\((\d+)ms/)?.[1] < 500, `${Date.now() - t4} ${o}`);
  world.tour = null;

  // 글자가 없는 것은 옆의 글에서 얼마 떨어졌는지로 누른다. 없으면 정해 둔 말로 멈춘다
  const hits2 = [];
  world.tour = (j) => {
    if (j.op === 'state') return { pkg: 'com.event.test', app: '행사', locked: false };
    if (j.op === 'tree') return { w: 1000, h: 2000, pkg: 'com.event.test', app: '행사', title: '', nodes: [{ i: 1, c: 'FrameLayout', b: [0, 0, 1000, 2000], f: '' }, node(2, '상자 고르기', 100)] };
    if (j.op === 'touch') { hits2.push(j.path); return null; }
  };
  await pc('look', 'phone'); await sleep(400);
  o = await did({ click: 'button "상자 고르기"', off: [10, 40] }, { drag: 'button "상자 고르기"', off: [30, 40], by: [-60, 0] });
  check('글에서 떨어진 자리를 누르고 끎', JSON.stringify(hits2) === '[[[600,945]],[[800,945],[200,945]]]', JSON.stringify(hits2) + o);
  o = await did({ wait_for: 'text "빨간 상자"', wait: 100, else: '빨간 상자가 없어 열지 않음' }, { click: 'button "상자 고르기"' });
  check('안 나타나면 정해 둔 말로 멈춤', o.includes('1 wait_for 실패: 빨간 상자가 없어 열지 않음') && hits2.length === 2, o);
  world.tour = null;

  // 있을 때만, 이것이 보일 때까지
  world.bank = ''; world.at = 'home'; await pc('look', 'phone');
  o = await did({ repeat: [{ click: 'button "가게"', if: 'button "가게"' }, { click: 'button "주문서로"', if: 'button "주문서로"' }], until: ['text "없는 글"', 'button "결제하기"'], max: 5 });
  check('보일 때까지 되풀이', world.at === 'pay' && /repeat: \d번 하고 끝남/.test(o), o);
  o = await did({ click: 'button "가게"', if: 'button "가게"' }, { click: 'button "가게"', unless: 'button "결제하기"' }, { wait_for: ['없는 글', '김철수'] });
  check('없으면 건너뛰고, 여럿 가운데 하나를 기다림', o.includes('1 click: 없어서 건너뜀') && o.includes('2 click: 이미 있어 건너뜀') && /3 wait_for: \d+ms/.test(o), o);
  o = await did({ repeat: [{ wait: 1 }], until: 'text "없는 글"', max: 2, wait: 100 });
  check('끝내 안 나타나면 실패', o.includes('2번 해도'), o);
  world.at = 'home'; await pc('look', 'phone'); setTimeout(() => { world.at = 'pay'; }, 900);
  o = await did({ click: 'button "주문서로"', unless: 'button "결제하기"' });
  check('기다리는 동안 이미 된 화면이 나타나면 건너뜀', o.includes('이미 있어 건너뜀') && +o.match(/\((\d+)ms/)[1] < 3000, o);
  check('되풀이도 저장할 모양으로 남음', (await pc('save')).out.includes('"repeat"'));
  world.bank = '';
  }
  me.stop();
  }
} finally {
  for (const k of kids) k.kill();
  await sleep(300);
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

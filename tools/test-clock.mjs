// 정해진 시각에 스스로 하기 시험: 시험용 엔진 · 중계 · 가짜 폰. 설치된 엔진도 진짜 폰도 건드리지 않는다. 창을 띄우지 않는다.
// node tools/test-clock.mjs
import { spawn } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { Phone, poster } from './fake-phone.mjs';

const bin = path.resolve(import.meta.dirname, '../engine/target/release');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pc-clock-')), saved = path.join(tmp, 'saved');
const PIPE = '\\\\.\\pipe\\pc-engine-clock', PORT = 7946, HOST = `test.invalid:${PORT}`, LOGIN = 'me@test.invalid', UNIT = 5;
const env = { ...process.env, PC_PIPE: PIPE, LOCALAPPDATA: tmp, PC_SAVED: saved, PC_COMMANDS: path.join(tmp, 'commands') };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : typeof extra === 'string' ? extra : JSON.stringify(extra)); };
for (const d of ['pc-relay/app', 'commands', 'saved']) fs.mkdirSync(path.join(tmp, d), { recursive: true });
fs.writeFileSync(path.join(tmp, 'pc-relay/config.json'), JSON.stringify({ port: PORT, host: HOST, login: LOGIN }));
fs.writeFileSync(path.join(tmp, 'policy.toml'), 'ask_window = false\n');

const kids = [], up = (exe, args) => { const k = spawn(path.join(bin, exe), args, { env, stdio: 'ignore', windowsHide: true }); kids.push(k); return k; };
const pc = (...a) => new Promise((done) => {
  const k = spawn(path.join(bin, 'pc.exe'), a, { env, windowsHide: true, cwd: tmp }); let out = '';
  k.stdout.on('data', (d) => (out += d)); k.stderr.on('data', (d) => (out += d)); k.on('close', (code) => done({ code, out: out.trim() }));
});
const board = () => new Promise((done) => http.get({ host: '127.0.0.1', port: PORT, path: '/api/poll?since=0&wait=0', headers: { Host: HOST, 'Tailscale-User-Login': LOGIN, 'X-Pc-Approve': '1' } }, (r) => { let t = ''; r.on('data', (d) => (t += d)); r.on('end', () => done(JSON.parse(t))); }));
const until = async (f, ms = 6000) => { const end = Date.now() + ms; for (;;) { const v = await f(); if (v || Date.now() > end) return v; await sleep(40); } };
const news = (name) => until(async () => (await board()).recent?.find((r) => r.what === name && r.news));

const HOME = 'com.sec.android.app.launcher', PIC = (n) => fs.readFileSync(path.join(import.meta.dirname, `pics/${n}.jpg`));
const world = {
  apps: ['메모', '메시지', '지도'], view: -1, // 최근 앱: 새것부터, 가운데에 있는 카드
  pkg: HOME, locked: false, off: false, paused: false, lent: false, take: false, opened: [], pressed: [], homes: 0, broken: 0, leave: false, deaf: 0, slides: 0, left: [],
  cards() {
    const card = (n, x) => ({ i: 100 + this.apps.indexOf(n), p: 0, c: 'FrameLayout', d: n, b: [x, 400, x + 600, 1500], f: 'ci' }), far = { i: 90, p: 0, c: 'FrameLayout', v: 'taskView', b: [0, 500, 60, 1400], f: 'ci' };
    const at = (k) => this.apps[this.view + k];
    return [{ i: 1, c: 'FrameLayout', b: [0, 0, 1000, 2000], f: 'c' }, at(2) && far, at(1) && card(at(1), -350), at(0) && card(at(0), 200), at(-1) && card(at(-1), 850), { i: 91, p: 0, c: 'Button', t: '모두 닫기', b: [300, 1700, 700, 1800], f: 'c' }].filter(Boolean);
  },
  front(app, pkg) { this.apps = [app, ...this.apps.filter((a) => a !== app)]; this.pkg = pkg; this.view = -1; },
  nodes() {
    const btn = (i, t, y) => ({ i, p: 0, c: 'Button', t, b: [0, y, 1000, y + 90], f: 'c' });
    return [{ i: 1, c: 'FrameLayout', b: [0, 0, 1000, 2000], f: 'c' }, ...(this.pkg === HOME ? [btn(9, '전화', 1800)] : [...(this.broken > 0 ? [] : [btn(2, '받기', 100)]), { i: 4, p: 0, c: 'TextView', t: '총 결제금액 9,900원', b: [0, 400, 900, 450], f: '' }, btn(3, '결제하기', 500)])];
  },
  run(j) {
    const pkg = this.view >= 0 ? HOME : this.pkg;
    if (j.op === 'state') return { pkg, app: pkg, locked: this.locked, off: this.off, paused: this.paused, lent: this.lent };
    if (this.paused) throw new Error('사용자가 폰에서 멈춤. 폰의 「폰 조작」 앱에서 다시 허용해야 함');
    if (this.lent) throw new Error('사용자가 폰을 쓰는 중');
    if (this.locked) throw new Error('폰이 잠겨 있음. 사용자가 풀어야 함');
    if (j.op === 'open' && this.pic) { this.opened.push(j.what); this.front(j.what, 'com.bank.test'); return { pkg: this.pkg, app: '은행' }; }
    if (j.op === 'shot' && this.pic) { this.shots++; return { value: { w: 1080, h: 2316, scale: 1 }, blob: PIC(this.pic) }; }
    if (j.op === 'touch' && this.pic && pkg === 'com.bank.test') { this.pressed.push(j.path); this.pic = 'visit'; return null; }
    if (j.op === 'tree' && this.pic && pkg === 'com.bank.test') return { w: 1080, h: 2316, pkg, app: '은행', title: '', nodes: [] };
    if (j.op === 'open') { this.opened.push(j.what); this.front(j.what, 'com.shop.test'); if (this.take) { this.take = false; this.lent = true; } if (this.leave) setTimeout(() => { this.front('게임', 'com.game.test'); }, 150); return { pkg: 'com.shop.test', app: '가게' }; }
    if (j.op === 'shot') return { value: { w: 500, h: 1000, scale: 0.5 }, blob: Buffer.from('사진') };
    if (j.op === 'tree') return { w: 1000, h: 2000, pkg, app: '가게', title: '', nodes: this.view >= 0 ? this.cards() : this.nodes() };
    if (j.op === 'touch' && this.view >= 0) {
      const [[x, y], [x2, y2]] = j.path; this.slides += y === y2;
      if (y2 < y - 300 && x > 200 && x < 800) { if (this.apps[this.view] !== this.glued) this.apps.splice(this.view, 1); this.view = Math.min(this.view, this.apps.length - 1); }
      // 겹쳐 쌓이는 모양에서는 조금 밀면 제자리로, 많이 밀면 두 장씩 넘어간다
      else { const far = Math.abs(x2 - x), n = this.stack ? (far < this.stack ? 0 : far < this.stack + 40 ? 1 : 2) : +(far > 200); this.view = Math.max(0, Math.min(this.apps.length - 1, this.view + n * Math.sign(x2 - x))); }
      return null;
    }
    // 단추를 누르면 다른 앱이 딸려 떴다 돌아온다
    if (j.op === 'act' || j.op === 'touch') { this.pressed.push(j.node ?? j.path); this.apps.splice(1, 0, '딸려 온 앱'); return null; }
    if (j.op === 'key' && j.key === 'recents' && this.view >= 0) { this.front(this.apps[0], 'com.shop.test'); return null; } // 두 번 누르면 앞의 앱으로
    if (j.op === 'key' && j.key === 'recents') { this.view = this.apps.length ? 0 : -1; return null; }
    if (j.op === 'key' && j.key === 'back') { if (this.deaf-- <= 0) this.view = -1; return null; }
    if (j.op === 'key' && j.key === 'home') { this.homes++; this.left.push(Date.now()); this.pkg = HOME; this.view = -1; this.broken--; return null; }
    return null;
  },
  clear() { Object.assign(this, { apps: ['메모', '메시지', '지도'], view: -1, pkg: HOME, opened: [], pressed: [], homes: 0, left: [], broken: 0, leave: false, locked: false, paused: false, lent: false, take: false, pic: false, shots: 0 }); },
};
const put = (name, s) => fs.writeFileSync(path.join(saved, `${name}.json`), JSON.stringify(s));
/** 지금 바로 할 차례인 일정 하나만 둔다 */
const plan = (name, p) => { const f = path.join(saved, '_when.json'); fs.writeFileSync(f + '.t', JSON.stringify({ [name]: { at: '00:00', since: '', ...p } })); for (let i = 0; ; i++) try { return fs.renameSync(f + '.t', f); } catch (e) { if (i > 40) throw e; Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 25); } }; // 엔진이 읽는 순간에는 바꿀 수 없다
const ran = () => { try { return JSON.parse(fs.readFileSync(path.join(saved, '_ran.json'), 'utf8')); } catch { return {}; } };

const args = (clock) => ['--pipe', PIPE, '--log', path.join(tmp, 'log'), '--policy', path.join(tmp, 'policy.toml'), '--phone-file', path.join(tmp, 'none.json'), '--droid-file', path.join(tmp, 'droid.json'), ...(clock ? ['--clock', String(UNIT)] : [])];
try {
  put('하나', { about: '하나', steps: [{ open: '가게', in: 'phone' }, { click: 'button "받기"', in: 'phone', wait: 500 }] });
  put('둘', { about: '둘', steps: [{ open: '둘째 가게', in: 'phone' }] });
  put('셋', { about: '셋', steps: [{ open: '가게', in: 'phone' }, { click: 'button "결제하기"', in: 'phone' }] });
  put('넷', { about: '넷', steps: [{ open: '은행', in: 'phone' }, { click: 'text "없는 글"', in: 'phone', wait: 20000 }] });
  put('다섯', { about: '다섯', steps: [{ open: '은행', in: 'phone' }, { wait_for: 'text "없는 글"', in: 'phone', wait: 20000 }] });
  put('여섯', { about: '여섯', steps: [{ open: '은행', in: 'phone' }, { repeat: [{ key: 'back', if: 'text "없는 글"', in: 'phone' }], until: 'text "없는 글"', max: 2, wait: 20000 }] });
  put('일곱', { about: '일곱', steps: [{ open: '은행', in: 'phone' }, { click: 'text "모으기 이자"', in: 'phone' }, { wait_for: ['text "없는 글"', 'text "확인"'], in: 'phone' }] });
  put('여덟', { about: '여덟', steps: [{ open: '가게', in: 'phone' }, { stop: '안 나올 말', if: 'button "없는 단추"', in: 'phone' }, { stop: '직접 볼 것이 있음', if: 'button "받기"', in: 'phone' }, { click: 'button "받기"', in: 'phone' }] });
  put('아홉', { about: '아홉', steps: [{ open: '둘째 가게', in: 'phone' }, { wait: 1000, in: 'phone' }] }); // 도는 동안 앞의 알림을 볼 틈
  fs.copyFileSync(path.resolve(import.meta.dirname, '../commands/_pc.py'), path.join(tmp, 'commands/_pc.py'));
  fs.writeFileSync(path.join(saved, '열.py'), '"""열"""\nimport ctypes\nfrom _pc import do\ndo({"open": "가게", "in": "phone"})\nprint("둘째 줄부터")\nprint("하나 적음", "관리자" if ctypes.windll.shell32.IsUserAnAdmin() else "보통")\n');
  fs.writeFileSync(path.join(saved, '열하나.py'), '"""열하나"""\nimport sys\nfrom _pc import look\nlook("phone")\nsys.exit("장부와 다름")\n');
  put('값', { about: '값', args: ['글'], steps: [{ type: '{글}' }] });

  // 정하기
  check('처음에는 없음', (await pc('when')).out === '정해 둔 것이 없음');
  let r = await pc('when', '아침', '08:00', '하나', '둘');
  check('매일 할 일을 정함', r.code === 0 && r.out === '아침: 매일 08:00 하나 · 둘', r.out);
  r = await pc('when', '월초', '1일', '09:30', '--say', '이자', '옮기는', '날');
  check('매월 알릴 것을 정함', r.code === 0 && r.out === '월초: 매월 1일 09:30 알림 「이자 옮기는 날」', r.out);
  check('목록', (await pc('when')).out.split('\n').length === 2);
  r = await pc('when', '물음', '08:00', '--ask', '하나', '둘');
  check('승인받고 할 일을 정함', r.code === 0 && r.out === '물음: 매일 08:00 승인받고 하나 · 둘', r.out);
  await pc('when', '물음', 'off');
  for (const [a, why] of [[['x', '08:00', '없음'], '저장한 명령이 아님'], [['x', '08:00', '값'], '값을 넣어야'], [['x', '8시', '하나'], '08:00 모양'], [['x', '30일', '08:00', '하나'], '28일까지'], [['x', '08:00'], '하나만'], [['x', '08:00', '--ask'], '하나만'], [['x'], '시각이 필요'], [['없음', 'off'], '그런 것이 없음']]) {
    r = await pc('when', ...a); check(`거절: ${a.join(' ')}`, r.code !== 0 && r.out.includes(why), r.out);
  }
  r = await pc('when', '월초', 'off');
  check('치움', r.code === 0 && !(await pc('when')).out.includes('월초') && (await pc('when')).out.includes('아침'), r.out);

  // 시키지 않은 시험용 엔진은 시계를 보지 않는다
  world.locked = true;
  plan('알림', { say: '이자 옮기는 날' });
  let engine = up('pc-engine.exe', args(false));
  up('pc-relay.exe', []);
  await until(async () => (await pc('status')).code === 0);
  await sleep(600);
  check('시험용 엔진은 스스로 하지 않음', !ran()['알림']);
  engine.kill(); await sleep(300);
  engine = up('pc-engine.exe', args(true));
  await until(async () => (await pc('status')).code === 0);

  // 알리기
  let n = await news('알림');
  check('폰에 알림', n?.place === '이자 옮기는 날' && n.ok && n.end === '완료', n);
  await sleep(400);
  check('한 번만', (await board()).recent.filter((x) => x.what === '알림').length === 1 && (await pc('when')).out.includes('이자 옮기는 날'));

  const post = poster(PORT, HOST, LOGIN), me = new Phone(post);
  await until(async () => (await me.join().catch(() => ({}))).digits);
  fs.copyFileSync(path.join(tmp, 'pc-relay/droid.json'), path.join(tmp, 'droid.json'));
  await me.join();
  me.loop(world);

  // 언제 시작하는지
  plan('아침', { run: ['하나', '둘'] });
  await sleep(900);
  check('잠겨 있으면 기다림', !world.opened.length && !ran()['아침']);
  Object.assign(world, { locked: false, pkg: 'com.game.test' });
  await sleep(700);
  check('다른 앱을 쓰는 중이면 기다림', !world.opened.length);
  world.pkg = HOME;
  n = await news('아침');
  check('홈 화면이 보이면 차례로 함', n?.ok && /^2개 됨 \(\d+초\)$/.test(n.place) && world.opened.join() === '가게,둘째 가게' && world.pressed.length === 1, [n, world.opened, world.pressed]);
  check('끝나면 홈으로', world.homes === 1 && world.pkg === HOME);
  check('새로 뜬 앱만 닫음', world.apps.join() === '메모,메시지,지도' && world.view === -1, world.apps);
  await sleep(700);
  check('하루에 한 번만', world.opened.length === 2 && ran()['아침'].ok && /^\d{4}-\d\d-\d\d$/.test(ran()['아침'].day), ran());

  // 안 되면 나중에 한 번 더
  world.clear(); world.broken = 1;
  const runs = path.join(saved, '_runs'), old = path.join(runs, '2020-01-01_0800_하나_1');
  /** 남긴 것: [폴더, 화면들, 답] */
  const kept = () => fs.readdirSync(runs).sort().map((d) => [d, fs.readdirSync(path.join(runs, d)).filter((f) => f !== '답.txt').sort(), fs.readFileSync(path.join(runs, d, '답.txt'), 'utf8')]);
  const wipe = () => fs.rmSync(runs, { recursive: true, force: true });
  const kept0 = kept();
  fs.mkdirSync(old, { recursive: true }); fs.writeFileSync(path.join(old, '답.txt'), ''); fs.utimesSync(old, 1, 1);
  check('됨으로 끝난 것도 화면과 답을 남김', kept0.length === 2 && ['하나', '둘'].every((n) => kept0.some(([d, f, t]) => new RegExp(`^\\d{4}-\\d\\d-\\d\\d_\\d{4}_${n}_1$`).test(d) && f.length === 1 && /^\d{6}\.jpg$/.test(f[0]) && t.startsWith('com.shop.test\n1 open: '))), kept0);
  plan('다시', { run: ['하나', '둘'] });
  await until(() => world.homes === 1);
  const left = kept(), [stuck] = left.filter(([d]) => d.endsWith('_막힘'));
  check('막힌 화면과 글을 남기고 오래된 것은 지움', !fs.existsSync(old) && left.filter(([d]) => d.endsWith('_막힘')).length === 1 && /_하나_1_막힘$/.test(stuck[0]) && stuck[1].length === 1 && fs.readFileSync(path.join(runs, stuck[0], stuck[1][0]), 'utf8') === '사진' && stuck[2].includes('2 click 실패'), left);
  await sleep(300);
  check('안 되면 홈으로 가서 기다림', world.opened.join() === '가게' && !ran()['다시'], world.opened);
  n = await news('다시');
  check('조금 뒤 안 된 것부터 다시', n?.ok && n.place.startsWith('2개 됨') && world.opened.join() === '가게,가게,둘째 가게', [n, world.opened]);
  world.clear(); world.broken = 9;
  plan('포기', { run: ['하나', '둘'] });
  n = await news('포기');
  check('두 번 안 되면 알리고 나머지는 함', n && !n.ok && n.end === '다시 확인' && n.place.startsWith('1개 됨 · 하나: button "받기" 없음') && world.opened.join() === '가게,가게,둘째 가게', [n, world.opened]);

  // 닫히지 않는 앱
  world.clear(); world.glued = '가게';
  plan('남음', { run: ['하나'] });
  n = await news('남음');
  check('못 닫은 앱은 결과에 적음', n?.ok && /^1개 됨 \(\d+초\) · 못 닫음: 가게$/.test(n.place) && world.apps.join() === '가게,메모,메시지,지도', [n, world.apps]);
  delete world.glued;

  // 사용자가 폰을 쓰기 시작하면
  world.clear(); world.leave = true; world.broken = 9; wipe();
  plan('비킴', { run: ['하나'] });
  await until(() => world.pkg === 'com.game.test');
  await sleep(1500);
  check('사용자가 다른 앱으로 가면 홈으로 보내지도 앱을 닫지도 않음', world.homes === 0 && world.apps[0] === '게임' && world.apps.includes('가게') && world.pkg === 'com.game.test' && world.pressed.length === 0, [world.homes, world.pkg]);
  check('그때는 까닭만 적고 화면은 찍지 않음', kept().length > 0 && kept().every(([, f, t]) => !f.length && t.includes('실패')), kept());

  // 글자를 사진에서 읽는 앱은 누르기 전에 본 것과 마지막에 본 것을 남긴다
  wipe(); world.clear(); world.pic = 'home';
  plan('봄', { run: ['일곱'] });
  n = await news('봄');
  const [seen] = kept(), jpg = (f) => fs.readFileSync(path.join(runs, seen[0], f)), at = seen[1].map((f) => f.slice(0, -4));
  check('됨으로 끝나도 누르기 전의 화면과 마지막 화면을 남김', n?.ok && kept().length === 1 && /_일곱_1$/.test(seen[0]) && seen[1].length === 2 && jpg(seen[1][0]).equals(PIC('home')) && jpg(seen[1][1]).equals(PIC('visit')) && seen[2].startsWith('com.bank.test\n'), [n, seen]);
  r = await pc('film', '일곱');
  check('저장한 명령의 줄이 어느 화면에서 보였는지', r.code === 0 && r.out.split('\n').slice(1).join() === `text "모으기 이자"  ${at[0]},text "없는 글"  안 보임,text "확인"  ${at[1]}`, r.out);
  check('명령에 없는 줄도 대 봄', (await pc('film', '일곱', 'text "사과 이야기"')).out.endsWith(`text "사과 이야기"  ${at[1]}`));
  check('그 화면에서 읽은 것', (await pc('film', '일곱', at[0])).out.includes('text "512,340원"') && (await pc('film')).out.endsWith(`${seen[0]}  2장`));
  r = await pc('film', '아홉');
  check('남긴 것이 없으면 알림', r.code !== 0 && r.out === '아홉: 남긴 화면이 없음', r.out);

  // 헤매는 것을 보고 사용자가 멈추면
  wipe(); world.clear(); world.pic = 'visit';
  plan('헤맴', { run: ['넷'] });
  await until(() => world.shots); await sleep(1500);
  const shots = world.shots; world.paused = true;
  n = await news('헤맴');
  check('사용자가 멈추면 그 앞의 화면과 까닭을 남김', n?.place.startsWith('넷: 폰에서 멈춤') && kept().length === 1 && /_넷_1_막힘$/.test(kept()[0][0]) && kept()[0][1].length === 1 && kept()[0][2].includes('실패'), [n, kept()]);
  check('멈춘 뒤에는 찍지 않음', world.shots === shots, [shots, world.shots]);
  for (const name of ['다섯', '여섯']) {
    world.clear(); world.pic = 'visit';
    plan(name, { run: [name] });
    await until(() => world.shots); world.paused = true;
    n = await news(name);
    check(`기다리는 중에 멈춰도 바로 끝냄 (${name})`, n?.place.startsWith(`${name}: 폰에서 멈춤`), n);
  }

  world.clear(); world.paused = true;
  plan('멈춤', { run: ['하나'] });
  await sleep(600);
  check('멈춰 둔 폰은 건드리지 않음', !world.opened.length);

  // 승인받고 시작하기. 멈춤부터 풀면 앞의 일정이 시작될 수 있다
  fs.rmSync(path.join(saved, '_when.json')); await sleep(300); world.clear();
  const key = crypto.generateKeyPairSync('ec', { namedCurve: 'P-256' }), other = crypto.generateKeyPairSync('ec', { namedCurve: 'P-256' });
  fs.writeFileSync(path.join(tmp, 'none.json'), JSON.stringify({ key: key.publicKey.export({ type: 'spki', format: 'der' }).toString('hex'), name: '시험 폰' }));
  const asked = (name, not) => until(async () => (await board()).opens.find((o) => o.code !== not && JSON.parse(o.body).what === `${name} 시작`));
  const say = async (url, v) => JSON.parse((await post(url, Buffer.from(JSON.stringify(v)))).body.toString());
  const sign = (c, k = key) => say('/api/sign', { code: c.code, sig: crypto.sign('sha256', Buffer.from('pc-approve\n' + c.body), k.privateKey).toString('hex') });
  plan('물음', { ask: true, run: ['하나'] });
  let c = await asked('물음');
  check('그 시각에 폰으로 물음', c && JSON.parse(c.body).place === '매일 00:00' && JSON.parse(c.body).facts.join() === '하나', c);
  await sleep(600);
  check('승인 전에는 홈 화면이 보여도 시작하지 않음', !world.opened.length && !ran()['물음'] && (await board()).opens.length === 1);
  await pc('do', JSON.stringify([{ key: 'home', in: 'phone' }]));
  check('다른 조작을 해도 취소되지 않음', (await board()).opens[0]?.code === c.code);
  r = await sign(c, other);
  check('다른 열쇠의 서명은 거절', !r.ok && (await board()).opens.length === 1, r);
  await sleep(400);
  world.pkg = 'io.github.gazuua.pcapprove';
  r = await sign(c); n = await news('물음');
  check('승인하면 승인 앱에서 바로 시작', r.ok && r.text === '시작함' && n?.ok && n.place.startsWith('1개 됨') && world.opened.join() === '가게' && world.pressed.length === 1, [r, n, world.opened]);
  check('같은 서명은 다시 못 씀', !(await sign(c)).ok && !(await board()).opens.length);

  world.clear(); world.broken = 2; world.pkg = 'com.game.test';
  plan('또', { ask: true, run: ['하나'] });
  c = await asked('또'); await sleep(400);
  let t = Date.now();
  await pc('approve', c.code, '응 시작해'); n = await news('또');
  check('승인한 직후면 쓰던 앱에서도 시작하고, 안 되면 바로 한 번 더', n?.ok && world.opened.join() === '가게,가게' && Date.now() - t < 600 * UNIT, [n, world.opened, Date.now() - t]);
  // 홈으로: 시작 · 막힘 · 다시 시작 · 끝
  check('방금 폰을 쓴 것이 우리면 기다리지 않음', world.left[2] - world.left[1] < 40 * UNIT, world.left.map((x) => x - world.left[0]));

  // 시작 · 막힘 · 다시 · 막힘 · 다음 명령 · 끝
  world.clear(); world.broken = 4;
  plan('넘김', { ask: true, run: ['하나', '둘'] });
  c = await asked('넘김'); await sign(c); n = await news('넘김');
  check('두 번 안 돼 다음 명령으로 넘어갈 때도 기다리지 않음', n?.place.startsWith('1개 됨 · 하나: button') && world.opened.join() === '가게,가게,둘째 가게' && world.left.length === 6 && world.left[4] - world.left[3] < 40 * UNIT, [n, world.opened, world.left.map((x) => x - world.left[0])]);

  // 도는 중에 「폰 쓰기」를 누르면: 안 된 것으로 치지 않고, 「PC 이어서」를 누를 때까지 기다렸다 그 명령부터 다시
  world.clear(); wipe(); world.take = true;
  plan('빌림', { ask: true, run: ['하나', '둘'] });
  c = await asked('빌림'); await sign(c);
  await until(() => world.lent); world.front('게임', 'com.game.test');
  await sleep(700 * UNIT); // 승인이 낡을 만큼
  let mid = await board();
  check('「폰 쓰기」를 누르면 건드리지도 알리지도 다시 묻지도 않음', world.opened.join() === '가게' && !mid.opens.length && !mid.recent.some((x) => x.what === '빌림' && x.news) && !ran()['빌림'] && world.pkg === 'com.game.test', [world.opened, mid.opens, world.pkg]);
  const homes = world.homes; world.lent = false;
  n = await news('빌림');
  check('「PC 이어서」를 누르면 쓰던 앱에서도 바로 그 명령부터 다시', n?.ok && n.place.startsWith('2개 됨') && world.opened.join() === '가게,가게,둘째 가게' && world.pressed.length === 1 && homes === 1, [n, world.opened, homes]);
  world.clear(); world.lent = true;
  plan('빌린 채', { run: ['하나'] });
  await sleep(600);
  check('폰을 쓰는 동안에는 시작하지 않음', !world.opened.length && !world.homes);
  world.lent = false; n = await news('빌린 채');
  check('돌려받으면 시작', n?.ok && world.opened.join() === '가게', [n, world.opened]);

  // 명령이 할 일이 아니라고 스스로 끝내면
  world.clear(); wipe();
  plan('끝냄', { ask: true, run: ['여덟', '아홉'] });
  c = await asked('끝냄'); await sign(c);
  const early = await news('여덟'), yet = ran()['끝냄'];
  n = await news('끝냄');
  check('stop은 그 자리에서 끝내고 나머지를 기다리지 않고 알림', early?.place === '직접 볼 것이 있음' && early.end === '다시 확인' && !yet && !world.pressed.length, [early, yet, world.pressed]);
  check('실패가 아니라 다시 하지 않고 이어서 다음 명령', n?.ok && /^2개 됨 \(\d+초\) · 여덟: 직접 볼 것이 있음$/.test(n.place) && world.opened.join() === '가게,둘째 가게' && world.homes === 2 && kept().every(([d]) => !d.endsWith('_막힘')), [n, world.opened, world.homes]);

  // 단계로 적을 수 없는 일은 파이썬으로
  world.clear(); wipe();
  plan('파이썬', { ask: true, run: ['열', '열하나', '둘'] });
  c = await asked('파이썬'); await sign(c);
  n = await until(async () => (await board()).recent?.find((r) => r.what === '파이썬' && r.news), 20000);
  const quiet = !(await board()).recent.some((r) => r.what === '열');
  check('파이썬도 차례로 돌리고, 마지막 줄을 결과에 함께 적음', !n?.ok && /^2개 됨 · 열하나: 장부와 다름 · 열: 하나 적음 보통$/.test(n?.place) && quiet && world.opened.join() === '가게,둘째 가게', [n, quiet, world.opened]);
  check('안 되면 한 번 더 하고, 본 것과 까닭을 남김', kept().filter(([d]) => d.includes('_열하나_') && d.endsWith('_막힘')).length === 2 && kept().filter(([d]) => d.includes('_열_')).length === 1, kept().map(([d]) => d));

  world.clear();
  plan('싫음', { ask: true, run: ['하나'] });
  c = await asked('싫음');
  r = await say('/api/deny', { code: c.code });
  await until(() => ran()['싫음']);
  await sleep(300);
  const after = await board();
  check('거절하면 그날은 하지도 알리지도 않음', r.ok && ran()['싫음']?.text === '거절함' && !world.opened.length && !after.opens.length && !after.recent.some((x) => x.what === '싫음'), [r, ran()['싫음'], after]);

  world.paused = true;
  plan('막힘', { ask: true, run: ['하나'] });
  c = await asked('막힘'); await sign(c); n = await news('막힘');
  check('승인했는데 시작할 수 없으면 바로 알림', n && !n.ok && n.place.includes('조작을 멈춰 둠'), n);
  const c2 = await asked('막힘', c.code);
  world.paused = false; await sleep(400);
  check('한참 못 시작하면 다시 물음', c2 && !world.opened.length, [c2, world.opened]);
  fs.rmSync(path.join(saved, '_when.json'));
  check('일정을 치우면 물은 것도 거둠', await until(async () => !(await board()).opens.length));

  // 승인이 필요하면
  world.clear();
  plan('결제', { run: ['셋', '하나'] });
  n = await news('결제');
  const b = await board();
  check('승인 앞에서 멈추고 나머지는 안 함', n && !n.ok && n.place === '셋: 승인을 기다림 · 안 한 것 하나' && b.opens.length === 1 && !world.pressed.length && world.homes === 0, [n, b.opens, world.homes]);
  plan('뒤', { run: ['둘'] });
  await sleep(700);
  check('기다리는 승인이 있으면 시작하지 않음', world.opened.length === 1 && (await board()).opens.length === 1);

  // 손으로 닫기
  fs.rmSync(path.join(saved, '_when.json')); world.clear();
  const go = (...s) => pc('do', JSON.stringify(s));
  r = await go({ close: '지도', in: 'phone' });
  check('이름으로 닫기', r.code === 0 && r.out.includes('지도 닫음') && world.apps.join() === '메모,메시지', [r.out, world.apps]);
  r = await go({ close: '없는 앱', in: 'phone' });
  check('없으면 까닭을 알림', r.code !== 0 && r.out.includes('최근 앱에 없는 앱이(가) 없음') && world.apps.length === 2, r.out);
  check('폰을 통째로 닫지는 않음', (await go({ close: 'phone' })).out.includes('이름을 적으세요') && world.apps.length === 2);
  r = await go({ open: '가게', in: 'phone' }, { click: 'button "받기"' }, { close: 'phone', new: true });
  check('한 번에 한 것도 새로 뜬 것만 닫음', r.code === 0 && world.apps.join() === '메모,메시지' && r.out.includes('딸려 온 앱'), [r.out, world.apps]);
  world.front('가게', 'com.shop.test'); world.pressed = []; world.deaf = 1; await pc('look', 'phone');
  r = await go({ click: 'button "받기"', in: 'phone' }, { close: 'phone', new: true });
  check('앱을 센 뒤 첫 「뒤로」가 듣지 않아도 하던 앱으로 돌아와 이어서 함', r.code === 0 && world.pressed[0] === 2 && world.apps.join() === '가게,메모,메시지', [r.out, world.pressed, world.apps]);
  world.deaf = 0;
  await go({ open: '가게', in: 'phone' });
  r = await go({ key: 'recents', in: 'phone' }, { click: 'button "모두 닫기"' });
  check('우리가 넘긴 화면에서는 이어서 누름', r.code === 0 && world.pressed.includes(91), r.out);
  r = await go({ close: '메시지', in: 'phone' });
  check('최근 앱이 떠 있어도 닫음', r.code === 0 && r.out.includes('메시지 닫음') && !world.apps.includes('메시지'), [r.out, world.apps]);
  for (const stack of [330, 250, 450]) {
    Object.assign(world, { apps: ['메모', '메시지', '지도', '날씨', '음악', '사진'], view: -1, pkg: HOME, stack });
    r = await go({ close: '음악', in: 'phone' }, { close: '메시지', in: 'phone' });
    check(`겹쳐 쌓인 카드에서도 그것만 닫음 (${stack})`, r.code === 0 && world.apps.join() === '메모,지도,날씨,사진', [r.out, world.apps]);
  }
  world.stack = 0;
  // 앱이 많이 떠 있어도 앞에서 다 훑지 않는다. 쓰던 앱을 그사이 또 써서 차례가 바뀐 것은 그대로 둔다
  const many = ['메모', '메시지', '지도', '날씨', '음악', '사진', '시계', '달력', '녹음', '연락처', '갤러리', '계산'];
  Object.assign(world, { apps: [...many], view: -1, pkg: HOME, slides: 0 });
  r = await go({ open: '가게', in: 'phone' }, { open: '음악', in: 'phone' }, { close: 'phone', new: true });
  check('새로 뜬 것을 닫고 나면 안 쓴 앱까지 넘겨 보지 않음', r.code === 0 && r.out.includes('가게 닫음') && world.apps.join() === ['음악', ...many.filter((a) => a !== '음악')].join() && world.slides <= many.length + 4, [r.out, world.apps, world.slides]);
  world.clear(); world.apps = ['메모', '메시지'];
  world.glued = '가게';
  r = await go({ open: '가게', in: 'phone' }, { close: 'phone', new: true });
  check('안 닫히는 것은 알리고 끝냄', r.code === 0 && r.out.includes('못 닫음: 가게') && world.apps.join() === '가게,메모,메시지', [r.out, world.apps]);
  r = await pc('sheet', '루틴');
  check('결과가 표에 쌓임', r.out.split('\n').length === 19 && r.out.includes(' | 싫음 | 거절 | 거절함') && r.out.startsWith('넣은 때 | 이름 | 상태 | 결과\n') && r.out.split('\n')[1].includes(' | 결제 | 다시 확인 | 셋: ') && r.out.includes(' | 아침 | 완료 | '), r.out);
  r = await pc('sheet', '명령 기록');
  check('명령마다 어디서 멈췄는지도', / \| 셋 \| 승인 대기 \| [\d.]+초 \| $/m.test(r.out) && / \| 하나 \| 멈춤 \| [\d.]+초 \| 2 click: button "받기" 없음$/m.test(r.out) && / \| 하나 \| 폰 씀 \| /.test(r.out) && / \| 둘 \| 완료 \| /.test(r.out) && / \| 여덟 \| 완료 \| [\d.]+초 \| 직접 볼 것이 있음$/m.test(r.out), r.out);
  me.on = false; me.cur?.cut?.();
} finally {
  for (const k of kids) k.kill();
  await sleep(300);
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

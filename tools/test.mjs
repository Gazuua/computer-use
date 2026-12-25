// 시험을 한 번에: 창을 띄우지 않는 것은 함께, 띄우는 것은 하나씩. 실패한 줄과 걸린 시간만 보인다.
// node tools/test.mjs [이름 …]   이름을 주면 그것만 (cargo chrome droid clock sheet screen web · app photo phone term gate hand quiet front)
//   창을 띄우거나 마우스를 쓰는 것(가운뎃점 뒤)은 5분 동안 손을 안 댔을 때만 하고, 손을 대면 바로 치웠다가 나중에 다시 한다. 3시간 안에 못 하면 미룬다(종료 코드 3).
//   --now 기다리지 않음 (사용자가 괜찮다고 했을 때만)   --quiet 앞을 가리는 것은 하지 않음
import { spawn } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';

const root = path.resolve(import.meta.dirname, '..'), LIMIT = 120_000;
const test = (file, ...args) => [process.execPath, [path.join(root, 'tools', `test-${file}.mjs`), ...args]];
const together = { chrome: test('chrome'), droid: test('droid'), clock: test('clock'), sheet: test('sheet'), screen: test('screen'), web: test('saved', 'web') };
const alone = { app: test('saved', 'app'), photo: test('photo'), phone: test('phone'), term: test('term'), gate: test('gate'), hand: test('hand'), quiet: test('quiet'), front: test('chrome-front') };

/** 사용자가 PC를 쓰는지 살핀다 */
const AWAY = +(process.env.PC_TEST_AWAY ?? 300) * 1000, PATIENCE = +(process.env.PC_TEST_WAIT ?? 10800) * 1000;
const user = {
  start() {
    this.k = spawn('pwsh', ['-NoProfile', '-File', path.join(root, 'tools/away.ps1'), ...(process.env.PC_TEST_ANY ? ['-Any'] : [])], { stdio: ['pipe', 'pipe', 'ignore'], windowsHide: true });
    this.last = null; this.heard = new Set(); let rest = '';
    this.k.stdout.on('data', (d) => { const v = (rest + d).split(/\r?\n/); rest = v.pop(); for (const l of v) { const s = l.match(/^s (\d+) (\d)/); if (s) this.last = { idle: +s[1], busy: s[2] === '1' }; else { if (l === 'back') this.back = true; for (const f of [...this.heard]) f(l); } } });
    this.k.on('close', () => { this.dead = true; for (const f of [...this.heard]) f('dead'); });
  },
  tell(t) { if (!this.dead) this.k.stdin.write(t + '\n'); },
  hear(want, ms) { return new Promise((done) => { const f = (l) => { if (want.includes(l)) end(l); }, end = (l) => { clearTimeout(t); this.heard.delete(f); done(l); }, t = setTimeout(() => end(null), ms); this.heard.add(f); }); },
  /** 자리를 비울 때까지. 그만 기다릴 때가 되면 false */
  async gone(until) {
    for (let told = false; ; ) {
      if (this.dead) return false;
      if (this.last && !this.last.busy && this.last.idle >= AWAY) return true;
      if (Date.now() > until) return false;
      if (!told && this.last) { told = true; console.log('PC를 쓰는 중이라 기다림'); }
      await new Promise((r) => setTimeout(r, 500));
    }
  },
};
const alive = new Set();

const run = (cmd, args, cwd = root) => new Promise((done) => {
  const env = { ...process.env, PATH: path.join(os.homedir(), '.cargo/bin') + path.delimiter + process.env.PATH };
  const k = spawn(cmd, args, { cwd, env, windowsHide: true }), t = Date.now(); let out = '';
  // 빌드가 쓰던 앱을 느리게 하지 않게. 낮춘 것은 딸린 프로그램에도 이어진다
  if (cmd === 'cargo') try { os.setPriority(k.pid, os.constants.priority.PRIORITY_BELOW_NORMAL); } catch { /* 이미 끝남 */ }
  alive.add(k); k.on('close', () => alive.delete(k));
  const late = setTimeout(() => { out += `\nFAIL ${LIMIT / 1000}초가 지나 멈춤`; k.kill(); }, LIMIT);
  k.stdout.on('data', (d) => (out += d)); k.stderr.on('data', (d) => (out += d));
  k.on('error', (e) => { clearTimeout(late); done({ code: 1, out: String(e), s: 0 }); });
  k.on('close', (code) => { clearTimeout(late); done({ code: code ?? 1, out, s: ((Date.now() - t) / 1000).toFixed(1) }); });
});
let bad = 0;
const say = (name, r) => {
  if (r.code) bad++;
  console.log(`${r.code ? '실패' : '통과'} ${name} ${r.s}초`);
  if (!r.code) return;
  // 실패한 확인과 그 아래에 찍힌 것만. 그런 줄이 없으면(중간에 죽음) 끝부분을
  const lines = r.out.trim().split('\n'), shown = []; let on = false;
  for (const l of lines) { if (/^OK /.test(l)) on = false; if (/^FAIL|^error|^warning|panicked|FAILED/.test(l)) on = true; if (on) shown.push(l); }
  console.log((shown.length ? shown.slice(0, 60) : lines.slice(-20)).map((l) => '    ' + l.slice(0, 400)).join('\n'));
};
const cargo = async () => {
  const engine = path.join(root, 'engine'), a = await run('cargo', ['clippy', '--release', '--all-targets', '--', '-D', 'warnings'], engine);
  return a.code ? a : run('cargo', ['test', '--release'], engine);
};

/** 창을 띄우는 것 하나. 사용자가 돌아오면 딸린 것까지 끄고 null */
const front = async (a) => {
  const before = new Set(alive), work = run(...a), k = [...alive].find((x) => !before.has(x));
  let back = false; const f = (l) => { if (!['back', 'dead'].includes(l) || back) return; back = true; spawn('taskkill', ['/PID', String(k.pid), '/T', '/F'], { windowsHide: true, stdio: 'ignore' }).on('close', () => user.tell('clean')); };
  user.heard.add(f);
  const r = await work;
  user.heard.delete(f);
  if (back) await user.hear(['cleaned', 'dead'], 4000);
  return back ? null : r;
};
const fronts = async (list) => {
  if (!list.length || flags.has('--quiet')) return list.length ? list.map(([n]) => n) : [];
  if (flags.has('--now')) { for (const [n, a] of list) say(n, await run(...a)); return []; }
  user.start();
  const until = Date.now() + PATIENCE, left = [...list];
  while (left.length && await user.gone(until)) {
    const ready = user.hear(['watching', 'blind', 'dead'], 5000);
    user.back = false; user.tell('watch');
    if (await ready !== 'watching') { console.log('사용자가 돌아오는지 볼 수 없어 하지 않음'); break; }
    // 시험이 움직인 마우스도 입력으로 세어지므로, 돌아오지 않은 동안은 다시 기다리지 않고 잇는다
    while (left.length && !user.back && !user.dead) {
      const r = await front(left[0][1]);
      if (r) { say(left[0][0], r); left.shift(); } else console.log(`${left[0][0]}: 사용자가 돌아와 멈추고 치움`);
    }
    user.tell('rest');
  }
  user.k.stdin.end();
  return left.map(([n]) => n);
};

const flags = new Set(process.argv.slice(2).filter((a) => a.startsWith('--')));
const want = process.argv.slice(2).filter((a) => !flags.has(a)), known = ['cargo', ...Object.keys(together), ...Object.keys(alone)], odd = [...want.filter((n) => !known.includes(n)), ...[...flags].filter((f) => !['--now', '--quiet'].includes(f))];
if (odd.length) { console.log(`모르는 이름: ${odd.join(' ')}\n있는 것: ${known.join(' ')}`); process.exit(2); }
const on = (n) => !want.length || want.includes(n);
let later = [];
await Promise.all([
  on('cargo') && cargo().then((r) => say('cargo', r)),
  ...Object.entries(together).filter(([n]) => on(n)).map(([n, a]) => run(...a).then((r) => say(n, r))),
  fronts(Object.entries(alone).filter(([n]) => on(n))).then((v) => (later = v)),
]);
if (later.length) console.log(`미룸 ${later.join(' ')}`);
console.log(bad ? `실패 ${bad}개` : later.length ? '나머지는 모두 통과' : '모두 통과');
process.exit(bad ? 1 : later.length ? 3 : 0);

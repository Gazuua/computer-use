// 시험을 한 번에: 창을 띄우지 않는 것은 함께, 띄우는 것은 하나씩. 실패한 줄과 걸린 시간만 보인다.
// node tools/test.mjs [이름 …]   이름을 주면 그것만 (cargo chrome droid clock sheet screen web · app photo phone term gate hand quiet front)
import { spawn } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';

const root = path.resolve(import.meta.dirname, '..'), LIMIT = 120_000;
const test = (file, ...args) => [process.execPath, [path.join(root, 'tools', `test-${file}.mjs`), ...args]];
const together = { chrome: test('chrome'), droid: test('droid'), clock: test('clock'), sheet: test('sheet'), screen: test('screen'), web: test('saved', 'web') };
const alone = { app: test('saved', 'app'), photo: test('photo'), phone: test('phone'), term: test('term'), gate: test('gate'), hand: test('hand'), quiet: test('quiet'), front: test('chrome-front') };

const run = (cmd, args, cwd = root) => new Promise((done) => {
  const env = { ...process.env, PATH: path.join(os.homedir(), '.cargo/bin') + path.delimiter + process.env.PATH };
  const k = spawn(cmd, args, { cwd, env, windowsHide: true }), t = Date.now(); let out = '';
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

const want = process.argv.slice(2), known = ['cargo', ...Object.keys(together), ...Object.keys(alone)], odd = want.filter((n) => !known.includes(n));
if (odd.length) { console.log(`모르는 이름: ${odd.join(' ')}\n있는 것: ${known.join(' ')}`); process.exit(2); }
const on = (n) => !want.length || want.includes(n);
await Promise.all([
  on('cargo') && cargo().then((r) => say('cargo', r)),
  ...Object.entries(together).filter(([n]) => on(n)).map(([n, a]) => run(...a).then((r) => say(n, r))),
  (async () => { for (const [n, a] of Object.entries(alone)) if (on(n)) say(n, await run(...a)); })(),
]);
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

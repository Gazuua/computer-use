// 폰 승인 흐름 시험: 시험용 엔진 · 중계 · 가짜 송금 창 · 가짜 폰(P-256 열쇠). 설치된 엔진은 건드리지 않는다.
// node tools/test-phone.mjs
import { spawn, spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { Phone, poster } from './fake-phone.mjs';

const bin = path.resolve(import.meta.dirname, '../engine/target/release');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pc-phone-'));
const PIPE = '\\\\.\\pipe\\pc-engine-test', PORT = 7941, HOST = `test.invalid:${PORT}`, LOGIN = 'me@test.invalid';
const env = { ...process.env, PC_PIPE: PIPE, LOCALAPPDATA: tmp };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : extra); };

fs.mkdirSync(path.join(tmp, 'pc-relay'));
fs.writeFileSync(path.join(tmp, 'pc-relay/config.json'), JSON.stringify({ port: PORT, host: HOST, login: LOGIN }));
const phoneFile = path.join(tmp, 'phone.json'), droidFile = path.join(tmp, 'droid.json');
fs.writeFileSync(path.join(tmp, 'policy.toml'), 'stop_on_mouse = false\n');

const TITLE = 'pc-send-test';
const form = `Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$f = New-Object Windows.Forms.Form -Property @{ Text='${TITLE}'; Width=420; Height=360; StartPosition='Manual'; Location='900,300' }
function L($t,$y) { $l = New-Object Windows.Forms.Label -Property @{ Text=$t; Top=$y; Left=10; Width=300 }; $f.Controls.Add($l); $l }
$null = L '받는 분' 10; $who = L '김철수' 32; $sum = L '이체금액 50,000원' 54; $null = L '수수료 500원' 76; $out = L 'count 0' 280
$script:n = 0; $y = 110
foreach ($t in '송금하기','현금매수','영구 삭제') { $b = New-Object Windows.Forms.Button -Property @{ Text=$t; Top=$y; Left=10; Width=140; Height=28 }
  $b.Add_Click({ $script:n++; $out.Text = "count $($script:n) " + $this.Text }); $f.Controls.Add($b); $y += 38 }
$c = New-Object Windows.Forms.Timer -Property @{ Interval=150 }; $c.Add_Tick({ if (Test-Path '${path.join(tmp, 'swap')}') { $who.Text = '이영희' } }); $c.Start()
$k = New-Object Windows.Forms.Timer -Property @{ Interval=70000 }; $k.Add_Tick({ $f.Close() }); $k.Start()
[void]$f.ShowDialog()`;

const kids = [];
const up = (cmd, args) => { const p = spawn(cmd, args, { env, stdio: 'ignore' }); kids.push(p); return p; };
const pc = (...a) => { const r = spawnSync(path.join(bin, 'pc.exe'), a, { env, encoding: 'utf8' }); return { code: r.status, out: (r.stdout + r.stderr).trim() }; };
const pcLater = (...a) => new Promise((done) => { const p = spawn(path.join(bin, 'pc.exe'), a, { env }); let o = ''; p.stdout.on('data', (d) => (o += d)); p.stderr.on('data', (d) => (o += d)); p.on('close', (code) => done({ code, out: o.trim() })); });
const doit = (...steps) => pc('do', JSON.stringify(steps));
const ask = (method, url, body, extra = {}) => new Promise((done) => {
  const headers = { Host: HOST, 'Tailscale-User-Login': LOGIN, 'X-Pc-Approve': '1', ...extra };
  for (const k of Object.keys(headers)) if (headers[k] === null) delete headers[k];
  const data = body && JSON.stringify(body);
  const r = http.request({ host: '127.0.0.1', port: PORT, method, path: url, headers: data ? { ...headers, 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(data) } : headers }, (res) => {
    let t = ''; res.setEncoding('utf8'); res.on('data', (d) => (t += d)); res.on('end', () => { let j = null; try { j = JSON.parse(t); } catch {} done({ status: res.statusCode, j }); });
  });
  r.on('error', (e) => done({ status: 0, j: null, e })); r.end(data);
});
const board = async (since = 0, wait = 0) => (await ask('GET', `/api/poll?since=${since}&wait=${wait}`)).j;
const keys = () => { const k = crypto.generateKeyPairSync('ec', { namedCurve: 'P-256' }); return { ...k, hex: k.publicKey.export({ type: 'spki', format: 'der' }).toString('hex') }; };
// PC 승인 창: 떠 있나 · 단추 누르기 (1 확인 · 2 취소)
const box = (code, press = 0) => spawnSync('pwsh', ['-NoProfile', '-Command', `$t = Add-Type -PassThru -Name U -Namespace T -MemberDefinition '[DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c,string t); [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);'
$h = $t::FindWindow([NullString]::Value, 'PC 조작 승인 ${code}'); if ($h -ne 0 -and ${press}) { [void]$t::PostMessage($h, 0x111, ${press}, 0) }; [int]($h -ne 0)`], { encoding: 'utf8' }).stdout.trim() === '1';
/** 보이는지까지. 앞에서 조작하는 동안에는 숨어 있다 */
const visible = (code) => spawnSync('pwsh', ['-NoProfile', '-Command', `$t = Add-Type -PassThru -Name V -Namespace T -MemberDefinition '[DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c,string t); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);'
[int]$t::IsWindowVisible($t::FindWindow([NullString]::Value, 'PC 조작 승인 ${code}'))`], { encoding: 'utf8' }).stdout.trim() === '1';
const sign = (k, body) => crypto.sign('sha256', Buffer.from('pc-approve\n' + body), k.privateKey).toString('hex');

try {
  up(path.join(bin, 'pc-engine.exe'), ['--pipe', PIPE, '--log', path.join(tmp, 'log'), '--policy', path.join(tmp, 'policy.toml'), '--phone-file', phoneFile, '--droid-file', droidFile]);
  up(path.join(bin, 'pc-relay.exe'), []);
  up('pwsh', ['-NoProfile', '-Command', form]);
  let o = '';
  for (let i = 0; i < 30 && !o.includes('송금하기'); i++) { await sleep(400); o = pc('look', TITLE).out; }
  const ref = (t) => o.split('\n').find((l) => l.includes(`button "${t}"`))?.split(' ')[0];
  const [pay, trade, del] = ['송금하기', '현금매수', '영구 삭제'].map(ref);
  const count = () => pc('look', TITLE, '--find', 'count').out.split('\n').pop().split('"')[1];

  // 접속 검사
  const deny = async (name, extra, want) => { const r = await ask('GET', '/api/poll?since=0&wait=0', null, extra); check(name, r.status === want, r.status); };
  // 앱이 새 버전을 직접 받는다. 크기를 알아야 받은 만큼이 보인다
  const apk = crypto.randomBytes(300_000);
  fs.mkdirSync(path.join(tmp, 'pc-relay/app'));
  fs.writeFileSync(path.join(tmp, 'pc-relay/app/pc-approve.apk'), apk);
  fs.writeFileSync(path.join(tmp, 'pc-relay/app/app.json'), '{"version":"1.7","code":7}');
  const file = await new Promise((done) => http.get({ host: '127.0.0.1', port: PORT, path: '/app', headers: { Host: HOST, 'Tailscale-User-Login': LOGIN } }, (r) => { const b = []; r.on('data', (d) => b.push(d)); r.on('end', () => done({ size: r.headers['content-length'], same: Buffer.concat(b).equals(apk) })); }));
  check('앱 파일을 크기와 함께 줌', file.size === '300000' && file.same, JSON.stringify(file));
  check('새 버전 번호를 알려 줌', (await board()).app === 7);
  await deny('다른 로그인 거절', { 'Tailscale-User-Login': 'other@test.invalid' }, 403);
  await deny('로그인 없음 거절', { 'Tailscale-User-Login': null }, 403);
  await deny('다른 주소 이름 거절', { Host: 'evil.invalid' }, 421);
  await deny('인터넷(funnel) 거절', { 'Tailscale-Funnel-Request': '?1' }, 403);
  await deny('웹 페이지가 부르면 거절', { Origin: 'https://evil.invalid' }, 403);
  await deny('앱 표시 없으면 거절', { 'X-Pc-Approve': null }, 403);

  // 등록
  const me = keys(), other = keys();
  check('열쇠가 아닌 것 거절', (await ask('POST', '/api/key', { key: 'abcd', name: 'x' })).status === 400);
  const reg = (await ask('POST', '/api/key', { key: me.hex, name: '시험 폰' })).j;
  check('등록 번호 여덟 자리', /^\d{8}$/.test(reg?.digits), JSON.stringify(reg));
  check('등록 전에는 서명해도 거절', await (async () => { const k = doit({ click: pay }).out.match(/\[(\w{4})\]/)[1]; const b = await board(); const r = await ask('POST', '/api/sign', { code: k, sig: sign(me, b.open.body) }); return !r.j.ok && count() === 'count 0'; })());
  fs.copyFileSync(path.join(tmp, 'pc-relay/phone.json'), phoneFile); // --phone 이 하는 일
  check('등록한 폰 번호가 보임', (await board()).phone === reg.digits);

  // 승인
  const r0 = (await board()).rev, waiting = (async () => { let v = { rev: r0 }; do v = await board(v.rev, 20); while (!v.open); return v; })(), t0 = Date.now();
  await sleep(300);
  const a = doit({ click: pay }, { wait: 50 });
  console.log(a.out);
  const b = await waiting, ms = Date.now() - t0;
  const body = JSON.parse(b.open.body);
  check('요청이 폰에 바로 감', ms < 3000, ms + 'ms');
  check('받는 사람 · 금액 · 수수료가 보임', body.facts.includes('받는 분: 김철수') && body.facts.includes('이체금액 50,000원') && body.facts.includes('수수료 500원'), JSON.stringify(body.facts));
  check('승인 전에는 안 눌림', a.code !== 0 && count() === 'count 0');
  const code = b.open.code, result = pcLater('wait', code);
  const s = (sig, c = code) => ask('POST', '/api/sign', { code: c, sig });
  check('PC 승인 창도 같이 뜸', box(code));
  check('창이 떠도 결과에는 안 섞임', !a.out.includes('새 창'), a.out);
  check('다른 열쇠의 서명 거절', !(await s(sign(other, b.open.body))).j.ok);
  check('금액을 바꾼 내용의 서명 거절', !(await s(sign(me, b.open.body.replace('50,000', '10,000')))).j.ok);
  check('엉뚱한 서명 거절', !(await s('zz')).j.ok && count() === 'count 0');
  const good = sign(me, b.open.body), ok = await s(good);
  check('지문 서명이 맞으면 실행', ok.j.ok && count() === 'count 1 송금하기', JSON.stringify(ok.j) + count());
  check('폰에는 화면 내용이 안 감', ok.j.text === '실행함', ok.j.text);
  const w = await result;
  check('pc wait 가 결과를 받음', w.code === 0 && w.out.includes('2 wait'), w.out);
  check('폰에서 승인하면 PC 창이 닫힘', !box(code));
  check('같은 서명 다시 쓰기 거절', !(await s(good)).j.ok && count() === 'count 1 송금하기');

  // 다음 요청에 앞의 서명
  const c2 = doit({ click: pay }).out.match(/\[(\w{4})\]/)[1];
  check('앞 요청의 서명을 새 요청에 거절', !(await s(good, c2)).j.ok && count() === 'count 1 송금하기');
  const wait2 = pcLater('wait', c2);
  check('폰에서 거절', (await ask('POST', '/api/deny', { code: c2 })).j.ok);
  const w2 = await wait2;
  check('거절이 pc wait 에 전해짐', w2.code !== 0 && w2.out.includes('거절'), w2.out);

  // 받는 사람이 바뀜
  const c3 = doit({ click: pay }).out.match(/\[(\w{4})\]/)[1], b3 = await board();
  fs.writeFileSync(path.join(tmp, 'swap'), ''); await sleep(700);
  const r3 = await s(sign(me, b3.open.body), c3), b4 = await board();
  check('그사이 받는 사람이 바뀌면 멈추고 다시 묻기', !r3.j.ok && b4.open?.code !== c3 && b4.open?.body.includes('이영희') && count() === 'count 1 송금하기', JSON.stringify(r3.j));
  doit({ wait: 10 });
  const b5 = await board();
  check('다른 조작을 하면 요청이 사라짐', b5.open === null && b5.recent[0].end === '취소');
  check('기록', b5.recent.map((x) => x.end).join() === '취소,다시 확인,거절,승인,취소', b5.recent.map((x) => x.end).join());

  // PC에서 새 버전 받게 하기
  const near = async (app) => (await ask('GET', `/api/poll?since=0&wait=0&app=${app}`)).j;
  let g = pc('app');
  check('새 버전 받기를 모르는 앱이면 까닭을 알림', g.code !== 0 && g.out.includes('모르는 버전') && (await near(6)).get === null, g.out);
  g = pc('app');
  const got = await near(6);
  check('승인 앱에 새 버전을 받게 함', g.code === 0 && g.out.includes('1.7') && got.get.what === 'app' && got.app === 7 && Math.abs(Date.now() - got.get.at) < 5000, [g.out, got.get]);
  await near(7); g = pc('app');
  check('이미 새 버전이면 시키지 않음', g.code === 0 && g.out.includes('이미 새 버전') && (await near(7)).get.at === got.get.at, g.out);
  check('다른 이름은 받지 않음', pc('app', 'x').code !== 0 && pc('app', 'ctl').out.includes('올려 둔 앱이 없음'));

  const t = doit({ click: trade });
  check('매매 주문은 승인 요청도 안 만듦', t.out.includes('직접') && (await board()).open === null);
  const c6 = doit({ click: del }).out.match(/\[(\w{4})\]/)[1];
  check('대화 승인도 그대로 됨', pc('approve', c6, '지워').code === 0 && count() === 'count 2 영구 삭제');
  const c7 = doit({ click: del }).out.match(/\[(\w{4})\]/)[1], w7 = pcLater('wait', c7); await sleep(300);
  check('PC 창에서 확인을 누르면 실행', box(c7, 1) && (await w7).code === 0 && count() === 'count 3 영구 삭제', count());
  const c8 = doit({ click: del }).out.match(/\[(\w{4})\]/)[1], w8 = pcLater('wait', c8); await sleep(300);
  check('PC 창에서 취소를 누르면 거절', box(c8, 2) && (await w8).out.includes('거절') && count() === 'count 3 영구 삭제', count());
  const c9 = doit({ click: del }).out.match(/\[(\w{4})\]/)[1]; await sleep(300);
  check('엔진은 승인 창을 보지 못함', box(c9) && pc('look', `PC 조작 승인 ${c9}`).out.includes('못 찾음'));
  check('상태에 폰이 보임', pc('status').out.includes('폰 연결됨'), pc('status').out);
  const log = fs.readdirSync(path.join(tmp, 'log')).map((f) => fs.readFileSync(path.join(tmp, 'log', f), 'utf8')).join('');
  check('기록에 폰 이름이 남음', log.includes('폰: 시험 폰') && log.includes('서명이 맞지 않음'));

  // PC와 폰의 승인이 함께 기다린다
  const post = poster(PORT, HOST, LOGIN), droid = new Phone(post);
  await droid.join();
  fs.copyFileSync(path.join(tmp, 'pc-relay/droid.json'), droidFile); // --droid 가 하는 일
  await droid.join();
  const shop = { paid: 0, run(j) {
    if (j.op === 'act') this.paid++;
    return j.op === 'tree' ? { w: 1000, h: 2000, pkg: 'com.shop.test', app: '가게', nodes: [{ i: 1, c: 'TextView', t: '총 결제금액 9,900원', b: [0, 0, 900, 50], f: '' }, { i: 2, c: 'Button', t: '결제하기', b: [0, 100, 900, 200], f: 'c' }] } : { pkg: 'com.shop.test', app: '가게' };
  } };
  const loop = droid.loop(shop), // 가짜 폰이 이 프로그램 안에 있어 기다리는 동안 멈추면 안 된다
    buy = async () => { const r = await pcLater('do', JSON.stringify([{ click: 'button "결제하기"', in: 'phone' }])); return r.out.match(/\[(\w{4})\]/)?.[1] || r.out; };
  for (let i = 0; i < 30 && !(await pcLater('status')).out.includes('폰 조작 연결됨'); i++) await sleep(100);
  const c11 = doit({ click: del, in: TITLE }).out.match(/\[(\w{4})\]/)[1], c12 = await buy();
  await sleep(300);
  const both = await board();
  check('PC와 폰의 요청이 함께 보임', both.opens.map((x) => x.code).join() === [c11, c12].join() && both.open.code === c11, JSON.stringify(both.opens));
  check('PC 승인 창도 둘 다 뜸', visible(c11) && visible(c12));
  check('뒤의 것부터 승인해도 그것만 실행', (await s(sign(me, both.opens[1]?.body), c12)).j.ok && shop.paid === 1 && count() === 'count 3 영구 삭제', count());
  const bodies = await s(sign(me, both.opens[1].body), c11);
  check('폰 요청의 서명을 PC 요청에 거절', !bodies.j.ok && count() === 'count 3 영구 삭제');
  check('앞의 것도 그대로 승인됨', (await s(sign(me, both.opens[0].body), c11)).j.ok && shop.paid === 1 && count() === 'count 4 영구 삭제', count());
  // 진짜 마우스 · 키보드를 쓰는 동안 승인 창이 초점을 가져가면 치던 글이 단추를 누른다
  const busy = pcLater('do', JSON.stringify([{ hover: del, in: TITLE }, { wait: 3500 }]));
  await sleep(600);
  const c13 = await buy(), hid = !visible(c13);
  check('앞에서 조작하는 동안에는 승인 창이 안 뜸', hid && (await busy).code === 0, (await busy).out);
  await sleep(500);
  check('끝나면 뜸', visible(c13));
  const busy2 = pcLater('do', JSON.stringify([{ hover: del, in: TITLE }, { wait: 2500 }]));
  await sleep(900);
  const hid2 = !visible(c13); await busy2; await sleep(200);
  check('떠 있던 승인 창은 숨었다가 돌아옴', hid2 && visible(c13), String(hid2));
  const w13 = pcLater('wait', c13);
  check('돌아온 창에서 확인을 누르면 실행', box(c13, 1) && (await w13).code === 0 && shop.paid === 2, String(shop.paid));
  // 승인 창의 「예」는 y로도 눌린다
  let safe = true, typed = 0;
  for (let i = 0; i < 4; i++) {
    const keys = pcLater('do', JSON.stringify(Array.from({ length: 25 }, () => ({ key: 'y', in: TITLE }))));
    await sleep(i * 120);
    const c = await buy(), k = await keys;
    await sleep(400);
    typed += k.code === 0;
    safe &&= (await board()).opens.some((x) => x.code === c) && shop.paid === 2;
  }
  check('y를 치는 중에 승인 창이 떠도 눌리지 않음', safe && typed === 4, `${safe} ${typed} ${shop.paid}`);
  droid.stop(); await loop;

  // 창을 띄워 두는 시간이 지나면 창만 닫힌다 (엔진을 2초짜리 설정으로 다시 켠다)
  const engine = kids[0], gone = new Promise((r) => engine.on('exit', r)); engine.kill(); await gone;
  fs.writeFileSync(path.join(tmp, 'policy.toml'), 'stop_on_mouse = false\nask_seconds = 2\n');
  up(path.join(bin, 'pc-engine.exe'), ['--pipe', PIPE, '--log', path.join(tmp, 'log'), '--policy', path.join(tmp, 'policy.toml'), '--phone-file', phoneFile]);
  await sleep(700);
  const again = pc('look', TITLE).out.split('\n').find((l) => l.includes('button "영구 삭제"'))?.split(' ')[0];
  const c10 = doit({ click: again }).out.match(/\[(\w{4})\]/)[1], up1 = box(c10);
  await sleep(2300);
  const b10 = await board();
  check('시간이 지나면 창만 닫히고 요청은 남음', up1 && !box(c10) && b10.open?.code === c10, `${up1} ${JSON.stringify(b10.open)}`);
  check('그 뒤에도 폰으로 승인됨', (await s(sign(me, b10.open.body), c10)).j.ok && count() === 'count 5 영구 삭제', count());
} finally {
  for (const k of kids) k.kill();
  await sleep(300);
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

// 폰 승인 시험: 숨은 크롬의 결제 단추를 가짜 폰(P-256 열쇠)의 서명으로 누른다. 창을 띄우지 않고 설치된 엔진 · 중계는 건드리지 않는다. node tools/test-approve.mjs
import { spawn } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { sleep, start } from './chrome.mjs';
import { Phone, poster } from './fake-phone.mjs';

const PORT = 7941, HOST = `test.invalid:${PORT}`, LOGIN = 'me@test.invalid';
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : `\n${typeof extra === 'string' ? extra : JSON.stringify(extra)}`); };

const page = `<!doctype html><meta charset=utf-8><title>시험 보내기</title><p>받는 분</p><p id=who>김철수</p><p>이체금액 50,000원</p><p>수수료 500원</p>
${['송금하기', '현금매수', '영구 삭제'].map((t) => `<button onclick="out.textContent='count '+(++n)+' ${t}'">${t}</button>`).join(' ')}<p id=out>count 0</p><script>let n=0</script>`;
const web = http.createServer((q, r) => r.writeHead(200, { 'content-type': 'text/html' }).end(page));
await new Promise((r) => web.listen(0, '127.0.0.1', r));
const site = `127.0.0.1:${web.address().port}`;

const ask = (method, url, body, extra = {}) => new Promise((done) => {
  const headers = { Host: HOST, 'Tailscale-User-Login': LOGIN, 'X-Pc-Approve': '1', ...extra };
  for (const k of Object.keys(headers)) if (headers[k] === null) delete headers[k];
  const data = body && JSON.stringify(body);
  const r = http.request({ host: '127.0.0.1', port: PORT, method, path: url, headers: data ? { ...headers, 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(data) } : headers }, (res) => {
    const t = []; res.on('data', (d) => t.push(d)); res.on('end', () => { const raw = Buffer.concat(t); let j = null; try { j = JSON.parse(raw); } catch { /* 글이 아님 */ } done({ status: res.statusCode, size: res.headers['content-length'], raw, j }); });
  });
  r.on('error', () => done({ status: 0, j: null })); r.end(data);
});
const board = async (since = 0, wait = 0) => (await ask('GET', `/api/poll?since=${since}&wait=${wait}`)).j;
const keys = () => { const k = crypto.generateKeyPairSync('ec', { namedCurve: 'P-256' }); return { ...k, hex: k.publicKey.export({ type: 'spki', format: 'der' }).toString('hex') }; };
const sign = (k, body, kind = 'pc-approve') => crypto.sign('sha256', Buffer.from(`${kind}\n${body}`), k.privateKey).toString('hex');
const codeOf = (r) => r.out.match(/\[(\w{4})\]/)?.[1];

const c = await start({ tag: 'approve', own: true }), { pc, act, evaluate, tmp } = c;
const home = path.join(tmp, 'local/pc-relay'), phoneFile = path.join(tmp, 'phone.json');
fs.mkdirSync(path.join(home, 'app'), { recursive: true });
fs.writeFileSync(path.join(home, 'config.json'), JSON.stringify({ port: PORT, host: HOST, login: LOGIN }));
const relay = spawn(path.join(import.meta.dirname, '../engine/target/release/pc-relay.exe'), [], { env: c.env, stdio: 'ignore' });
try {
  let o = (await act({ open: `http://${site}/` })).out;
  const ref = (t) => o.split('\n').find((l) => l.includes(`button "${t}"`))?.match(/e\d+/)?.[0];
  const [pay, trade, del] = ['송금하기', '현금매수', '영구 삭제'].map(ref), tab = o.match(/(t\d+) chrome "시험 보내기"/)?.[1];
  // 엔진이 하는 말이 아니라 페이지에 물어서 센다
  const count = () => evaluate(site, 'out.textContent');
  check('준비: 요소를 다 찾음', pay && trade && del && tab && await count() === 'count 0', o);

  // 접속 검사
  const deny = async (name, extra, want) => { const r = await ask('GET', '/api/poll?since=0&wait=0', null, extra); check(name, r.status === want, String(r.status)); };
  await deny('다른 로그인 거절', { 'Tailscale-User-Login': 'other@test.invalid' }, 403);
  await deny('로그인 없음 거절', { 'Tailscale-User-Login': null }, 403);
  await deny('다른 주소 이름 거절', { Host: 'evil.invalid' }, 421);
  await deny('인터넷(funnel) 거절', { 'Tailscale-Funnel-Request': '?1' }, 403);
  await deny('웹 페이지가 부르면 거절', { Origin: 'https://evil.invalid' }, 403);
  await deny('앱 표시 없으면 거절', { 'X-Pc-Approve': null }, 403);

  // 앱이 새 버전을 직접 받는다. 크기를 알아야 받은 만큼이 보인다
  const apk = crypto.randomBytes(300_000);
  fs.writeFileSync(path.join(home, 'app/pc-approve.apk'), apk);
  fs.writeFileSync(path.join(home, 'app/app.json'), '{"version":"1.7","code":7}');
  const file = await ask('GET', '/app');
  check('앱 파일을 크기와 함께 줌', file.size === '300000' && file.raw.equals(apk), file.size);
  check('새 버전 번호를 알려 줌', (await board()).app === 7);

  // 등록
  const me = keys(), other = keys(), s = (sig, code) => ask('POST', '/api/sign', { code, sig });
  check('열쇠가 아닌 것 거절', (await ask('POST', '/api/key', { key: 'abcd', name: 'x' })).status === 400);
  const reg = (await ask('POST', '/api/key', { key: me.hex, name: '시험 폰' })).j;
  check('등록 번호 여덟 자리', /^\d{8}$/.test(reg?.digits), reg);
  const c0 = codeOf(await act({ click: pay })), r0 = await s(sign(me, (await board()).open.body), c0);
  check('등록 전에는 서명해도 거절', !r0.j.ok && await count() === 'count 0', r0.j);
  fs.copyFileSync(path.join(home, 'phone.json'), phoneFile); // --phone 이 하는 일
  check('등록한 폰 번호가 보임', (await board()).phone === reg.digits);

  // 승인
  const rev = (await board()).rev, waiting = (async () => { let v = { rev }; do v = await board(v.rev, 20); while (!v.open || v.open.code === c0); return v; })();
  await sleep(300);
  const a = await act({ click: pay }, { wait: 50 }), t0 = Date.now(), b = await waiting, body = JSON.parse(b.open.body), code = b.open.code;
  check('요청이 폰에 바로 감', Date.now() - t0 < 1500 && code === codeOf(a), a.out);
  check('받는 사람 · 금액 · 수수료가 보임', ['받는 분: 김철수', '이체금액 50,000원', '수수료 500원'].every((x) => body.facts.includes(x)), body.facts);
  check('승인 전에는 안 눌림', a.code !== 0 && await count() === 'count 0', a.out);
  const result = pc('wait', code), good = sign(me, b.open.body);
  check('다른 열쇠의 서명 거절', !(await s(sign(other, b.open.body), code)).j.ok);
  check('금액을 바꾼 내용의 서명 거절', !(await s(sign(me, b.open.body.replace('50,000', '10,000')), code)).j.ok);
  check('원격 화면용 서명 거절', !(await s(sign(me, b.open.body, 'pc-hand'), code)).j.ok);
  check('엉뚱한 서명 거절', !(await s('zz', code)).j.ok && await count() === 'count 0');
  const ok = await s(good, code);
  check('지문 서명이 맞으면 실행', ok.j.ok && await count() === 'count 1 송금하기', ok.j);
  check('폰에는 화면 내용이 안 감', ok.j.text === '실행함', ok.j.text);
  const w = await result;
  check('pc wait 가 결과를 받음', w.code === 0 && w.out.includes('2 wait'), w.out);
  check('같은 서명 다시 쓰기 거절', !(await s(good, code)).j.ok && await count() === 'count 1 송금하기');

  // 다음 요청에 앞의 서명
  const c2 = codeOf(await act({ click: pay }));
  check('앞 요청의 서명을 새 요청에 거절', !(await s(good, c2)).j.ok && await count() === 'count 1 송금하기');
  const wait2 = pc('wait', c2);
  check('폰에서 거절', (await ask('POST', '/api/deny', { code: c2 })).j.ok);
  const w2 = await wait2;
  check('거절이 pc wait 에 전해짐', w2.code !== 0 && w2.out.includes('거절'), w2.out);

  // 받는 사람이 바뀜
  const c3 = codeOf(await act({ click: pay })), b3 = await board();
  await evaluate(site, "who.textContent = '이영희'");
  const r3 = await s(sign(me, b3.open.body), c3), b4 = await board();
  check('그사이 받는 사람이 바뀌면 멈추고 다시 묻기', !r3.j.ok && b4.open?.code !== c3 && b4.open?.body.includes('이영희') && await count() === 'count 1 송금하기', [r3.j, b4.open]);
  await act({ wait: 10 });
  const b5 = await board(), ends = b5.recent.map((x) => x.end).join();
  check('다른 조작을 하면 요청이 사라짐', b5.open === null && b5.recent[0].end === '취소', b5.recent);
  check('기록', ends === '취소,다시 확인,거절,승인,취소', ends);

  check('매매 주문은 승인 요청도 안 만듦', (await act({ click: trade })).out.includes('직접') && (await board()).open === null && await count() === 'count 1 송금하기');
  const c6 = codeOf(await act({ click: del }));
  check('대화 승인도 그대로 됨', (await pc('approve', c6, '지워')).code === 0 && await count() === 'count 2 영구 삭제', await count());
  check('상태에 폰이 보임', (await pc('status')).out.includes('폰 연결됨'), (await pc('status')).out);

  // PC에서 새 버전 받게 하기
  const near = async (app) => (await ask('GET', `/api/poll?since=0&wait=0&app=${app}`)).j;
  let g = await pc('app');
  check('새 버전 받기를 모르는 앱이면 까닭을 알림', g.code !== 0 && g.out.includes('모르는 버전') && (await near(6)).get === null, g.out);
  g = await pc('app');
  const got = await near(6);
  check('승인 앱에 새 버전을 받게 함', g.code === 0 && g.out.includes('1.7') && got.get?.what === 'app' && got.app === 7 && Math.abs(Date.now() - got.get.at) < 5000, [g.out, got.get]);
  await near(7); g = await pc('app');
  check('이미 새 버전이면 시키지 않음', g.code === 0 && g.out.includes('이미 새 버전') && (await near(7)).get.at === got.get.at, g.out);
  check('다른 이름은 받지 않음', (await pc('app', 'x')).code !== 0 && (await pc('app', 'ctl')).out.includes('올려 둔 앱이 없음'));

  // PC와 폰의 승인이 함께 기다린다
  const droid = new Phone(poster(PORT, HOST, LOGIN));
  await droid.join();
  fs.copyFileSync(path.join(home, 'droid.json'), path.join(tmp, 'droid.json')); // --droid 가 하는 일
  await droid.join();
  const shop = { paid: 0, run(j) {
    if (j.op === 'act') this.paid++;
    return j.op === 'tree' ? { w: 1000, h: 2000, pkg: 'com.shop.test', app: '가게', nodes: [{ i: 1, c: 'TextView', t: '총 결제금액 9,900원', b: [0, 0, 900, 50], f: '' }, { i: 2, c: 'Button', t: '결제하기', b: [0, 100, 900, 200], f: 'c' }] } : { pkg: 'com.shop.test', app: '가게' };
  } }, loop = droid.loop(shop);
  for (let i = 0; i < 30 && !(await pc('status')).out.includes('폰 조작 연결됨'); i++) await sleep(100);
  const c11 = codeOf(await act({ click: del })), c12 = codeOf(await act({ click: 'button "결제하기"', in: 'phone' })), both = await board();
  check('PC와 폰의 요청이 함께 보임', c11 && c12 && both.opens.map((x) => x.code).join() === [c11, c12].join() && both.open.code === c11, both.opens);
  check('PC 요청의 서명을 폰 요청에 거절', !(await s(sign(me, both.opens[0].body), c12)).j.ok && shop.paid === 0, String(shop.paid));
  check('뒤의 것부터 승인해도 그것만 실행', (await s(sign(me, both.opens[1].body), c12)).j.ok && shop.paid === 1 && await count() === 'count 2 영구 삭제', await count());
  check('폰 요청의 서명을 PC 요청에 거절', !(await s(sign(me, both.opens[1].body), c11)).j.ok && await count() === 'count 2 영구 삭제');
  check('앞의 것도 그대로 승인됨', (await s(sign(me, both.opens[0].body), c11)).j.ok && shop.paid === 1 && await count() === 'count 3 영구 삭제', await count());
  droid.stop(); await loop;

  // 원격 화면 열기. 맞는 서명에는 열쇠가 아닌 것을 넣어, 화면을 띄우기 전에 끝나게 한다
  const h = codeOf(await pc('hand', tab, '시험 로그인')), card = (await board()).hand;
  const open = async (key, sig) => (await ask('POST', '/api/open', { code: h, key, sig, w: 384, h: 640 })).j, eph = keys().hex, text = `${card?.body}\n${eph}`;
  check('폰에 할 일이 감', card?.code === h && JSON.parse(card.body).what === '시험 로그인', card);
  for (const [n, sig] of [['다른 열쇠의', sign(other, text, 'pc-hand')], ['승인용', sign(me, text)], ['폰의 일회용 열쇠를 바꾼', sign(me, `${card?.body}\n${keys().hex}`, 'pc-hand')]]) {
    const r = await open(eph, sig);
    check(`원격 화면: ${n} 서명 거절`, !r.ok && r.text === '서명이 맞지 않음', r);
  }
  const shut = await ask('GET', `/api/frame?code=${h}&since=0`), typed = await ask('POST', '/api/input', { code: h, n: 1, data: '00' });
  check('원격 화면: 열기 전에는 안 보이고 입력도 안 됨', shut.status !== 200 && typed.status !== 200, [shut.status, typed.status]);
  const fine = await open('abcd', sign(me, `${card?.body}\nabcd`, 'pc-hand'));
  check('원격 화면: 맞는 서명은 열쇠까지 봄', !fine.ok && fine.text === '열쇠가 아님', fine);
  check('원격 화면: 한 번 쓴 요청은 다시 못 엶', (await open(eph, sign(me, text, 'pc-hand'))).text === '이미 끝난 요청');

  const log = fs.readdirSync(path.join(tmp, 'log')).map((f) => fs.readFileSync(path.join(tmp, 'log', f), 'utf8')).join('');
  check('기록에 폰 이름이 남음', log.includes('폰: 시험 폰') && log.includes('서명이 맞지 않음'));
} catch (e) { bad++; console.log('FAIL', e.stack); } finally {
  relay.kill();
  await c.stop();
  web.close();
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

// 앱 화면을 꾸민 상태로 찍는다 (사용자 폰 조건: 폭 384 · 글자 115%). node tools/shot-ui.mjs <나갈 폴더>
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
const out = path.resolve(process.argv[2] || '.'), web = path.resolve(import.meta.dirname, '../phone/app/src/main/assets/web'), ctl = path.resolve(import.meta.dirname, '../phone/ctl/src/main/assets/web');
const chrome = ['C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'].find((p) => fs.existsSync(p));
fs.mkdirSync(out, { recursive: true });
const now = Date.now(), min = 60_000, jobs = [], sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const card = (what, place, facts) => ({ code: 'gm4x', until: 0, body: JSON.stringify({ code: 'gm4x', what, place, facts }) });
const base = { link: 'ok', phone: '48201957', key: { digits: '48201957' }, notify: true, battery: true, version: '1.1', code: 1, app: 1, dark: false, scale: 1.15, opens: [], recent: [] };
const recent = [['주문하기', 'chrome · 쿠팡 주문/결제', '승인', 6], ['송금하기', 'chrome · 토스뱅크 이체', '다시 확인', 41], ['영구 삭제', 'explorer · 다운로드', '거절', 95], ['결제하기', 'chrome · 네이버페이', '실패', 130], ['shift+delete · 보고서 최종_진짜최종.pdf', 'explorer · 문서', '만료', 1500]].map(([what, place, end, m]) => ({ what, place, end, at: now - m * min }));
const send = card('송금하기', 'chrome · 이체 확인', ['받는 분: 김철수', '입금계좌: 카카오뱅크 3333-01-1234567', '이체금액: 50,000원', '수수료: 500원']);
const buy = card('84,300원 결제하기', 'chrome · 주문/결제', ['상품명: 삼성전자 정품 25W 초고속 충전기 C타입 케이블 포함 2개입', '총 상품금액 81,300원', '배송비 +3,000원', '총 결제금액 84,300원']);
const phone = { ...card('결제하기', '폰 · 배달앱 · 주문서', ['받는 분: 김철수', '총 결제금액: 21,900원']), code: 'k7pw' };
const shots = {
  ask: { ...base, opens: [send], recent }, two: { ...base, opens: [buy, phone], recent }, buy: { ...base, opens: [buy], recent, dark: true }, empty: { ...base, recent },
  first: { ...base, phone: '', notify: false }, down: { ...base, link: 'pc', recent: recent.slice(0, 2) },
  set: { ...base, tab: 'set' }, set2: { ...base, tab: 'set', phone: '', notify: false, battery: false, link: 'ts', app: 2, dark: true },
  get: { ...base, tab: 'set', app: 2, get: 45, what: 'app' }, set3: { ...base, tab: 'set', ctl: 2, ctlHas: null }, set4: { ...base, tab: 'set', ctl: 2, ctlHas: { code: 2, version: '1.2' } },
};
// 폰 조작 앱
const hand = { link: 'ok', on: true, digits: '48201957', paused: false, battery: true, version: '1.1', dark: false, scale: 1.15 };
const hands = { 'c-first': { ...hand, link: 'new', on: false, battery: false }, 'c-ok': hand, 'c-stop': { ...hand, paused: true, dark: true }, 'c-down': { ...hand, link: 'ts' }, 'c-use': { ...hand, lent: true } };
for (const [name, s] of [...Object.entries(shots), ...Object.entries(hands)]) {
  const mine = name in hands, js = mine ? 'ctl.js' : 'app.js';
  const html = fs.readFileSync(mine ? path.join(ctl, 'ctl.html') : path.join(web, 'index.html'), 'utf8').replace('<head>', `<head><base href="${pathToFileURL(web)}/">`)
    .replace(`<script src="${js}">`, `<script>window.${mine ? 'ctl' : 'pcApp'}={state:()=>${JSON.stringify(JSON.stringify(s))}}</script><script src="${mine ? pathToFileURL(path.join(ctl, js)) : js}">`)
    .replace('</body>', s.tab ? '<script>[...document.querySelectorAll(".ph-tabs button")].pop().click()</script></body>' : '</body>');
  const f = path.join(out, name + '.html');
  fs.writeFileSync(f, html);
  // 창 폭의 하한(500)에 걸리지 않게 384 폭의 틀 안에 띄운다
  const frame = path.join(out, name + '.f.html');
  fs.writeFileSync(frame, `<body style="margin:0"><iframe src="${name}.html" style="border:0;width:384px;height:800px"></iframe>`);
  // 크롬은 바로 끝난 것처럼 돌아오고 뒤에서 찍는다
  const png = path.join(out, name + '.png'), prof = path.join(out, 'p-' + name);
  fs.rmSync(png, { force: true });
  spawnSync(chrome, ['--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run', '--allow-file-access-from-files', `--user-data-dir=${prof}`, '--force-device-scale-factor=2', '--window-size=600,800', '--virtual-time-budget=2500', `--screenshot=${png}`, pathToFileURL(frame).href], { timeout: 30_000 });
  jobs.push((async () => {
    for (let i = 0; i < 100 && !(fs.existsSync(png) && fs.statSync(png).size); i++) await sleep(200);
    await sleep(600);
    fs.rmSync(f); fs.rmSync(frame);
    try { fs.rmSync(prof, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }); } catch { /* 크롬이 아직 쥐고 있으면 둔다 */ }
    console.log(name, fs.existsSync(png) ? '찍음' : '못 찍음');
  })());
}
await Promise.all(jobs);

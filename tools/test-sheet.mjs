// 모아 둔 결과의 시험: pc sheet · MCP · 중계. 엔진 없이 돈다. node tools/test-sheet.mjs
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';

const bin = path.resolve(import.meta.dirname, '../engine/target/release'), tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pc-sheet-'));
const PORT = 7948, HOST = `test.invalid:${PORT}`, LOGIN = 'me@test.invalid';
const env = { ...process.env, PC_PIPE: '\\\\.\\pipe\\pc-engine-none', LOCALAPPDATA: tmp, PC_SAVED: path.join(tmp, 'saved') };
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : typeof extra === 'string' ? extra : JSON.stringify(extra)); };
const pc = (input, ...a) => { const r = spawnSync(path.join(bin, 'pc.exe'), a, { env, encoding: 'utf8', input: typeof input === 'string' ? input : JSON.stringify(input) }); return { code: r.status, out: (r.stdout + r.stderr).trim() }; };
/** 넣은 때를 뺀 내용 */
const cells = (name) => pc('', 'sheet', name).out.replace(/^(넣은 때|\d{4}-\d\d-\d\d \d\d:\d\d) \| /gm, '');
const ask = (method, url, extra = {}) => new Promise((done) => {
  const headers = { Host: HOST, 'Tailscale-User-Login': LOGIN, 'X-Pc-Approve': '1', ...extra };
  const r = http.request({ host: '127.0.0.1', port: PORT, method, path: url, headers }, (res) => { let t = ''; res.setEncoding('utf8'); res.on('data', (d) => (t += d)); res.on('end', () => { let j = null; try { j = JSON.parse(t); } catch { /* 글이 아님 */ } done({ status: res.statusCode, j }); }); });
  r.on('error', () => done({ status: 0, j: null })); r.end();
});

fs.mkdirSync(path.join(tmp, 'pc-relay'));
fs.writeFileSync(path.join(tmp, 'pc-relay/config.json'), JSON.stringify({ port: PORT, host: HOST, login: LOGIN }));
const relay = spawn(path.join(bin, 'pc-relay.exe'), [], { env, stdio: 'ignore', windowsHide: true });
try {
  // 명령
  check('처음에는 없음', pc('', 'sheet').out === '모아 둔 표가 없음');
  let r = pc({ cols: ['상품', '가격'], rows: [['물', 900], ['빵', '2,900원']] }, 'sheet', '가격', '-');
  check('표를 만들며 넣음', r.code === 0 && r.out === '가격: 이제 2줄', r.out);
  r = pc({ cols: ['가격', '상품', '링크'], rows: [[3000, '우유', 'https://a.test/1']] }, 'sheet', '가격', '-');
  check('이어서 넣고 칸을 늘림', r.out === '가격: 이제 3줄' && cells('가격') === '상품 | 가격 | 링크\n우유 | 3000 | https://a.test/1\n빵 | 2,900원\n물 | 900', cells('가격'));
  r = pc({ cols: ['a'], rows: [[1], [1, 2]] }, 'sheet', '틀림', '-');
  check('틀리면 하나도 안 넣음', r.code !== 0 && r.out.includes('2번째 줄') && pc('', 'sheet').out === '가격: 3줄', r.out);

  // 함께 넣기
  const many = await Promise.all(Array.from({ length: 8 }, (_, i) => new Promise((done) => {
    const p = spawn(path.join(bin, 'pc.exe'), ['sheet', '함께', '-'], { env, windowsHide: true }); p.on('close', done); p.stdin.end(JSON.stringify({ cols: ['번호'], rows: [[i], [i + 100]] }));
  })));
  check('여럿이 함께 넣어도 빠지지 않음', many.every((c) => c === 0) && pc('', 'sheet').out.includes('함께: 16줄') && pc('', 'sheet').out.split('\n').length === 2, [many, pc('', 'sheet').out]);

  // Claude의 도구
  const m = spawn(path.join(bin, 'pc.exe'), ['mcp'], { env, windowsHide: true }); let mo = '';
  m.stdout.on('data', (d) => (mo += d));
  const call = async (id, args) => { m.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method: 'tools/call', params: { name: 'sheet', arguments: args } }) + '\n'); for (let i = 0; i < 100; i++) { const l = mo.split('\n').find((x) => x.includes(`"id":${id}`)); if (l) return JSON.parse(l).result; await new Promise((x) => setTimeout(x, 30)); } return null; };
  let a = await call(1, { name: '가격', rows: [['껌', 500]] });
  check('도구로 넣음', a?.isError === false && a.content[0].text === '가격: 이제 4줄', a);
  a = await call(2, { name: '가격', cols: '["상품"]', rows: '[["차"]]' });
  check('글로 감싼 배열도 받음', a?.content[0].text === '가격: 이제 5줄', a);
  a = await call(3, { name: '없는 표' });
  check('없는 표', a?.isError === true && a.content[0].text.includes('없는 표'), a);
  m.kill();

  // 폰이 보는 것
  for (let i = 0; i < 50 && (await ask('GET', '/api/sheets')).status !== 200; i++) await new Promise((x) => setTimeout(x, 100));
  const list = (await ask('GET', '/api/sheets')).j.sheets, id = list.find((s) => s.name === '가격').id;
  check('엔진이 꺼져 있어도 목록이 보임', list.length === 2 && list[0].name === '가격' && list[0].n === 5 && list[0].at > Date.now() - 60000, list);
  const get = async () => (await ask('GET', `/api/sheet?id=${id}`)).j;
  let s = await get();
  check('표가 새것부터', s.cols.join() === '상품,가격,링크' && s.rows.map((x) => x.v[0]).join() === '차,껌,우유,빵,물', s);
  const milk = s.rows[2].id;
  r = await ask('POST', `/api/row?id=${milk}&gone=1`); s = await get();
  check('지움', r.status === 200 && s.rows.map((x) => x.v[0]).join() === '차,껌,빵,물', s);
  await ask('POST', `/api/row?id=${milk}&gone=0`); s = await get();
  check('되돌리면 제자리에', s.rows[2].id === milk && s.rows[2].v[2] === 'https://a.test/1', s);
  check('없는 것은 까닭을 알림', (await ask('GET', '/api/sheet?id=99')).j.text === '없는 표' && (await ask('POST', '/api/row?id=999&gone=1')).status === 400);
  check('남이나 웹 페이지는 못 봄', (await ask('GET', '/api/sheets', { 'Tailscale-User-Login': 'x@test.invalid' })).status === 403 && (await ask('GET', '/api/sheets', { Origin: 'https://a.test' })).status === 403 && (await ask('POST', `/api/row?id=${milk}&gone=1`, { 'X-Pc-Approve': '0' })).status === 403);

  // 치우기
  r = pc('', 'sheet', '가격', 'off');
  check('표를 치움', r.code === 0 && pc('', 'sheet').out === '함께: 16줄' && pc('', 'sheet', '가격').code !== 0 && (await get()).text === '없는 표', r.out);
  check('같은 이름은 새 표로', pc({ cols: ['새 칸'], rows: [[1]] }, 'sheet', '가격', '-').out === '가격: 이제 1줄' && cells('가격') === '새 칸\n1');
} finally {
  relay.kill();
  await new Promise((r) => setTimeout(r, 300));
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

// 저장한 명령 시험: 해낸 단계를 줄로 바꿔 저장하고 그대로 다시 한다. node tools/test-saved.mjs
// 웹은 숨은 크롬에서, 앱은 시험용 창에서. 앱도 뒤에서만 조작하므로 진짜 마우스는 쓰지 않는다.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { sleep, start } from './chrome.mjs';

// 웹과 앱을 나눠 함께 돌린다
const part = process.argv[2];
if (!part) {
  const run = (n) => new Promise((done) => { const p = spawn(process.execPath, [import.meta.filename, n]); let t = ''; p.stdout.on('data', (d) => (t += d)); p.stderr.on('data', (d) => (t += d)); p.on('close', (code) => done({ t, code })); });
  const got = await Promise.all(['web', 'app'].map(run));
  console.log(got.map((g) => g.t.trim()).join('\n'));
  process.exit(got.some((g) => g.code) ? 1 : 0);
}
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : `\n${typeof extra === 'string' ? extra : JSON.stringify(extra)}`); };
const html = (title, body) => `<!doctype html><meta charset=utf-8><title>${title}</title><body>${body}`;
const page = (u) => {
  const q = u.searchParams.get('q');
  if (u.pathname === '/item') return html(`상품 ${u.searchParams.get('n')}`, `<h1>상품 ${u.searchParams.get('n')}</h1><button onclick="this.nextSibling.textContent=' 담김 '+(++window.k||(window.k=1))">담기</button><b></b>`);
  // 찾기 전에도 같은 이름의 링크가 있다. 앞 페이지의 것을 누르면 틀린다
  return html('시험 가게', `<form><input name=q placeholder="상품 검색"><button>검색</button></form>${q ? `<h2>${q.replace(/[<&]/g, '')} 결과</h2>` : ''}
    <a href="/item?n=${q ? 'found' : 'home'}" target=_blank>첫 상품</a> <button>찜</button><button onclick="this.textContent='찜함'">찜</button><button>찜</button>
    <button onclick="setTimeout(()=>late.innerHTML='<button>늦은 단추</button>',900)">늦게</button><p id=late></p><button onclick="this.nextSibling.textContent=' 결제됨'">결제하기</button><b></b>`);
};
const web = http.createServer((q, r) => { const u = new URL(q.url, 'http://x'); setTimeout(() => { r.setHeader('content-type', 'text/html'); r.end(page(u)); }, u.searchParams.has('q') ? 300 : 0); });
await new Promise((r) => web.listen(0, '127.0.0.1', r));
const URL0 = `http://127.0.0.1:${web.address().port}`;
const c = await start({ tag: `saved_${part}` });
const dir = c.env.PC_SAVED, pc = c.pc, act = c.act;
const save = (name, s) => { const f = path.join(c.tmp, 'in.json'); fs.writeFileSync(f, JSON.stringify(s)); return pc('save', name, f); };
const id = (o, t) => o.split('\n').find((l) => l.includes(t))?.match(/e\d+/)?.[0];
let app, r, o;
try {
  if (part === 'web') {
  r = await act({ open: URL0 });
  o = r.out;
  r = await act({ type: '충전기', into: id(o, 'edit "상품 검색"') }, { click: id(o, 'button "검색"') });
  r = await act({ click: id(r.out, 'link "첫 상품"') || id((await pc('look', '시험 가게')).out, 'link "첫 상품"') });
  r = await act({ click: id(r.out, 'button "담기"') });
  check('준비: 손으로 한 번', r.out.includes('담김 1'), r.out);
  r = await pc('save');
  const steps = r.out.split('\n').map((l) => JSON.parse(l));
  check('해낸 단계가 줄로 나옴', steps.length === 5 && steps[1].into === 'edit "상품 검색"' && steps[2].click === 'button "검색"' && steps[4].click === 'button "담기"' && !/"[ewt]\d+"/.test(r.out), r.out);
  check('자리가 바뀐 곳에만 in', !steps[1].in && !steps[2].in && /^chrome /.test(steps[4].in), r.out);
  delete steps[4].in;
  steps[1].type = '{상품}';
  r = await save('담기', { about: '찾아서 담기', args: ['상품'], steps: [...steps, { wait_for: 'text "담김 1"' }, { close: 'chrome "상품 *"', new: true }] });
  check('저장', r.code === 0 && fs.existsSync(path.join(dir, '담기.json')), r.out);
  check('사용법에 나옴', (await pc()).out.includes('찾아서 담기: pc 담기 <상품>'), (await pc()).out);
  const before = (await pc('look')).out.split('\n').filter((l) => /^t\d/.test(l)).length;
  r = await pc('담기', '무선 "이어폰" *');
  check('다시 하기: 새 페이지를 기다렸다가 새 탭까지', r.code === 0 && /^담기: 됨 \([\d.]+초\)$/.test(r.out), r.out);
  const tabs = (await pc('look')).out;
  check('새로 연 탭만 닫음', tabs.split('\n').filter((l) => /^t\d/.test(l)).length === before + 1 && tabs.includes('상품 found') && !tabs.includes('상품 home'), tabs);
  r = await pc('담기');
  check('값이 모자라면 사용법', r.code !== 0 && r.out.includes('pc 담기 <상품>'), r.out);

  await act({ open: `${URL0}/?q=a` });
  r = await act({ click: 'button "찜"', wait: 500 });
  check('같은 것이 여럿이면 누르지 않음', r.code !== 0 && r.out.includes('3개라 하나로 정할 수 없음') && !r.out.includes('찜함'), r.out);
  r = await act({ click: 'button "늦게"' }, { click: 'button "늦은 단추"' }, { click: 'button "찜" #2/3' });
  check('늦게 뜨는 것을 기다리고 몇째인지로 누름', r.code === 0 && r.out.includes('찜함'), r.out);
  r = await act({ click: 'button "찜" #2/3', wait: 500 });
  check('개수가 달라지면 누르지 않음', r.code !== 0 && r.out.includes('3개여야 하는데 2개'), r.out);
  r = await act({ click: 'button "늦게"', unless: 'button "늦은 단추"' }, { click: 'button "늦게"', unless: ['link "없음"', 'link "첫 *"'] });
  check('이미 있으면 건너뜀', r.code === 0 && r.out.match(/건너뜀/g)?.length === 2, r.out);
  await act({ open: `${URL0}/item?n=9` });
  r = await act({ repeat: [{ click: 'button "담기"' }], until: ['text "담김 3"', 'text "없음"'], max: 6, wait: 400 }, { click: 'button "없는 것"', if: 'button "없는 것"' });
  check('웹에서 보일 때까지 되풀이하고 멈춤', r.code === 0 && r.out.includes('repeat: 3번 하고 끝남') && r.out.includes('없어서 건너뜀') && r.out.includes('담김 3'), r.out);
  r = await act({ repeat: [{ click: 'button "담기"' }], on: 'text "다른 화면"', max: 2 });
  check('정한 화면이 아니면 누르지 않음', r.code !== 0 && r.out.includes('화면이 아니라서') && !r.out.includes('담김 4'), r.out);
  await act({ open: `${URL0}/?q=a` });
  await save('결제', { steps: [{ click: 'button "결제하기"' }] });
  r = await pc('결제');
  const code = r.out.match(/승인 필요 \[(\w{4})\]/)?.[1];
  check('저장한 명령도 결제 앞에서는 멈춤', r.code !== 0 && code && !r.out.includes('결제됨'), r.out);
  r = await pc('approve', code, '시험 승인');
  check('승인하면 이어서 함', r.code === 0 && r.out.includes('결제됨'), r.out);

  for (const [name, s, why] of [['look', { steps: [{ key: 'enter' }] }, '이미 쓰는 이름'], ['table', { steps: [{ key: 'enter' }] }, '이미 쓰는 이름'], ['a b', { steps: [{ key: 'enter' }] }, '이름에는'], ['x', { steps: [{ click: 'e3' }] }, '번호 e3'], ['x', { steps: [{ click: [1, 2] }] }, '좌표'], ['x', { step: [] }, '형식 오류']]) {
    r = await save(name, s);
    check(`저장 거절: ${why} (${name})`, r.code !== 0 && r.out.includes(why), r.out);
  }
  const m = c.mcp();
  await m.ask('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 't', version: '1' } });
  r = await m.tool('save', { name: '찜', about: '찜하기', steps: [{ open: `${URL0}/?q=b` }, { click: 'button "찜" #2/3' }] });
  check('MCP로 저장', !r.isError && r.content[0].text.includes('pc 찜'), r);
  const run = (await m.ask('tools/list')).result.tools.find((t) => t.name === 'run');
  check('MCP 목록에 바로 보임', run.description.includes('- 찜: 찜하기: pc 찜') && run.description.includes('- table: '), run);
  r = await m.tool('look', { target: '시험 가게' });
  check('그 사이트를 읽으면 그곳의 명령만 나옴', /\n저장한 명령: (찜 · 담기 <상품>|담기 <상품> · 찜)$/.test(r.content[0].text), r);
  const [d1, d2] = [await m.tool('do', { steps: [{ open: `${URL0}/item?n=1` }] }), await m.tool('do', { steps: [{ open: `${URL0}/item?n=2` }] })].map((x) => x.content[0].text);
  check('하는 동안에는 되풀이하지 않음', !d1.includes('저장한 명령') && !d2.includes('저장한 명령'), d1 + d2);
  r = await m.tool('save', { name: '찜둘', steps: [{ open: `${URL0}/` }, { click: 'button "찜" #1/3' }] });
  check('같은 곳에 비슷한 것이 있으면 알려 줌', !r.isError && r.content[0].text.includes('하나로 합치세요') && r.content[0].text.includes('- 찜하기: pc 찜') && !r.content[0].text.includes('카톡'), r);
  r = await m.tool('save', { name: '찜둘', steps: [] });
  check('치우면 되살릴 것은 남음', !r.isError && !fs.existsSync(path.join(dir, '찜둘.json')) && fs.existsSync(path.join(dir, '찜둘.bak')), r);
  const long = new Date(Date.now() - 61 * 24 * 3600_000), had = (await pc('sheet', '명령 기록')).out;
  check('돌린 기록이 쌓임', /^넣은 때 \| 명령 \| 상태 \| 걸린 시간 \| 멈춘 곳\n/.test(had) && /\| 담기 \| 완료 \| [\d.]+초 \|\s*$/m.test(had) && /\| 결제 \| 승인 대기 \| /.test(had), had);
  const db = new DatabaseSync(path.join(dir, '_sheets.db'));
  db.prepare("UPDATE rows SET at = ? WHERE cells ->> 0 = '담기'").run(+long);
  db.close();
  fs.utimesSync(path.join(dir, '담기.json'), long, long);
  const old = (await m.ask('tools/list')).result.tools.find((t) => t.name === 'run').description;
  check('오래 안 쓴 것은 이름만', /그 밖에: 담기$/.test(old) && !old.includes('- 담기') && (await pc()).out.includes('오래 안 쓴 것: 담기') && !(await pc('look', '시험 가게')).out.includes('담기 <상품>'), old);
  r = await m.tool('run', { name: '담기', args: ['a'] });
  check('숨긴 것도 쓰면 다시 보임', !r.isError && (await pc('look', '시험 가게')).out.endsWith('저장한 명령: 담기 <상품> · 찜'), r);
  r = await m.tool('run', { name: '찜' });
  check('MCP로 돌리고 어느 탭인지 받기', !r.isError && /^찜: 됨 \([\d.]+초\)\nt\d+ chrome "시험 가게" 127/.test(r.content[0].text), r);
  r = await m.tool('save', { name: '찜' });
  check('저장한 내용 보기', !r.isError && JSON.parse(r.content[0].text).steps.length === 2, r);
  r = await m.tool('save', { name: '찜', steps: [{ click: 'button "없는 것"', wait: 500 }] });
  check('고쳐 저장하면 앞의 것이 남음', !r.isError && JSON.parse(fs.readFileSync(path.join(dir, '찜.bak'), 'utf8')).steps.length === 2, r);
  r = await m.tool('run', { name: '찜' });
  check('못 찾으면 비슷한 것을 알려 줌', r.isError && r.content[0].text.includes('button "없는 것" 없음. 비슷한 것:'), r);
  check('처음 멈춘 것은 그냥 알림', !r.content[0].text.includes('고친 뒤로'), r);
  r = await m.tool('run', { name: '찜' });
  check('또 멈추면 고치라고 알림', r.isError && r.content[0].text.endsWith('고친 뒤로 2번 가운데 2번 멈춤. 이어서 끝내고 고쳐 저장하세요'), r);

  } else {
  const f = path.join(c.tmp, 'app.ps1');
  fs.writeFileSync(f, `\ufeffAdd-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form -Property @{ Text='pc-saved-app'; Width=360; Height=300; StartPosition='Manual'; Location='900,200' }
function add($t, $y, $p, $to) { $c = New-Object "Windows.Forms.$t" -Property $p; $c.Left = 20; $c.Top = $y; $to.Controls.Add($c); $c }
$b = add Button 20 @{ Text='열기'; Width=100; Height=30 } $f
$res = add Label 60 @{ Text='보낸 것 없음'; Width=300 } $f
$b.Add_Click({ $w = New-Object Windows.Forms.Form -Property @{ Text='pc-saved-방'; Width=320; Height=200; StartPosition='Manual'; Location='950,300' }
  $t = add TextBox 20 @{ Width=200; Height=60; Multiline=$true; AccessibleName='글' } $w
  $s = add Button 90 @{ Text='보내기'; Width=100; Height=30 } $w
  $s.Add_Click({ $res.Text = '보냄: ' + $t.Text.Replace("\`r\`n", '/'); $t.Text = '' }.GetNewClosure()); $w.Show() })
$k = New-Object Windows.Forms.Timer -Property @{ Interval=60000 }; $k.Add_Tick({ $f.Close() }); $k.Start(); [void]$f.ShowDialog()`);
  app = spawn('pwsh', ['-NoProfile', '-File', f], { stdio: 'ignore' });
  for (let i = 0; i < 80 && !(await pc('look')).out.includes('pc-saved-app'); i++) await sleep(100);
  await pc('look', 'pc-saved-app');
  r = await act({ click: id((await pc('look', 'pc-saved-app')).out, 'button "열기"') }, { wait: 300 });
  r = await pc('look', 'pc-saved-방');
  r = await act({ set: id(r.out, 'edit "글"'), text: '손으로' }, { click: id(r.out, 'button "보내기"') });
  o = (await pc('save')).out.split('\n').slice(-4).map((l) => JSON.parse(l));
  check('앱 단계도 줄로', o[0].in === 'pwsh "pc-saved-app"' && o[2].in === 'pwsh "pc-saved-방"' && o[2].set === 'edit "글"' && !o[3].in, o);
  const room = 'pwsh "pc-saved-방"';
  r = await save('보내기', { about: '보내기', args: ['글'], steps: [{ click: 'button "열기"', in: 'pwsh "pc-saved-app"', unless: room }, { set: 'edit "글"', text: '{글}', in: room }, { click: 'button "보내기"' }, { wait_for: 'edit "글" = ""' }, { close: room, new: true }] });
  r = await pc('보내기', '첫 줄\r\n"둘째" * {글}');
  let seen = (await pc('look', 'pc-saved-app')).out;
  check('열려 있던 창은 그대로 쓰고 닫지 않음', r.code === 0 && seen.includes('보냄: 첫 줄/"둘째" * {글}') && (await pc('look')).out.includes('pc-saved-방'), r.out + seen);
  await act({ close: room });
  r = await pc('보내기', '두 번째');
  seen = (await pc('look', 'pc-saved-app')).out;
  check('닫혀 있으면 열었다가 닫음', r.code === 0 && seen.includes('보냄: 두 번째') && !(await pc('look')).out.includes('pc-saved-방'), r.out + seen);
  r = await act({ repeat: [{ click: 'button "열기"', in: 'pwsh "pc-saved-app"' }], until: room, max: 3 }, { repeat: [{ close: room }], max: 1 });
  check('앱에서 창이 뜰 때까지 되풀이', r.code === 0 && r.out.includes('1번 하고 끝남') && !(await pc('look')).out.includes('pc-saved-방'), r.out);
  const t = Date.now();
  r = await act({ click: 'button "열기"', in: 'pwsh "pc-saved-*방"', wait: 1500 });
  check('없는 창이면 정한 만큼 기다리고 멈춤', r.code !== 0 && r.out.includes('비슷한 것: "pc-saved-app"') && Date.now() - t > 1500 && Date.now() - t < 3500, r.out);
  }
} finally {
  app?.kill();
  await c.stop();
  web.close();
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

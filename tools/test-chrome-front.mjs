// 보이는 크롬에서만 되는 것: 진짜 마우스 · 키보드 · 끌기 · 알림 창 · 스크립트가 여는 창. node tools/test-chrome-front.mjs
import http from 'node:http';
import { sleep, start } from './chrome.mjs';

let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : `\n${extra}`); };
const page = `<!doctype html><meta charset=utf-8><title>앞 가게 시험</title><body style="font-family:sans-serif;height:2500px">
<button id=real>진짜만</button> <span id=out>대기</span> <button id=pop>상품 창</button> <button id=al>알림</button> <button id=cf>삭제 확인</button><br>
<input id=t aria-label="검색칸"><p id=keys>키 없음</p>
<div id=a draggable=true style="width:90px;height:40px;background:#cde" role=button>끌 것</div><div id=b style="width:200px;height:80px;margin:20px;background:#eee" role=button>놓을 곳</div>
<div style="height:1200px"></div><iframe srcdoc="<meta charset=utf-8><button onclick=&quot;this.textContent=event.isTrusted?'틀 진짜':'틀 가짜'&quot;>틀 단추</button>" style="margin-left:60px"></iframe>
<script>const $=(i)=>document.getElementById(i),say=(t)=>$('out').textContent=t;
$('real').onclick=(e)=>say(e.isTrusted?'진짜 클릭':'가짜 클릭');$('real').oncontextmenu=(e)=>{e.preventDefault();say('오른쪽 클릭')};
$('pop').onclick=()=>window.open('/new');$('al').onclick=()=>{alert('재고 없음');say('알림 닫힘')};$('cf').onclick=()=>say(confirm('삭제할까요?')?'지움':'안 지움');
$('t').onkeydown=(e)=>$('keys').textContent=(e.isTrusted?'진짜 ':'가짜 ')+e.key;
$('a').ondragstart=(e)=>e.dataTransfer.setData('text','x');$('b').ondragover=(e)=>e.preventDefault();$('b').ondrop=(e)=>{e.preventDefault();say('놓음')};</script>`;
const web = http.createServer((q, r) => r.writeHead(200, { 'content-type': 'text/html' }).end(q.url === '/new' ? '<meta charset=utf-8><title>열린 창</title><p>새 상품</p>' : page));
await new Promise((r) => web.listen(0, '127.0.0.1', r));
const c = await start({ headless: false, tag: 'front' }), { pc, act } = c;
try {
  let r = await act({ open: `http://127.0.0.1:${web.address().port}/` });
  const o = r.out, tab = o.match(/\bt\d+/)[0], ref = (t, all = o) => all.split('\n').find((l) => l.includes(t))?.split(' ')[0];
  // 뒤에 있는 탭에서
  r = await act({ click: ref('"진짜만"') });
  check('뒤에 있는 탭을 그대로 누름', r.out.includes('가짜 클릭') && !(await pc('look')).out.includes(`${tab} chrome "앞 가게 시험" 127.0.0.1:${web.address().port} [`), r.out);
  r = await act({ click: ref('"알림"') });
  console.log('뒤에 있는 탭의 알림:', r.out.replaceAll('\n', ' | ').slice(0, 400));
  r = await act({ click: ref('"삭제 확인"') });
  console.log('뒤에 있는 탭의 확인 창:', r.out.replaceAll('\n', ' | ').slice(0, 400));
  // 앞에서
  r = await act({ click: ref('"진짜만"'), mouse: true });
  check('진짜 마우스', r.out.includes('진짜 클릭'), r.out);
  r = await act({ right: ref('"진짜만"') });
  check('오른쪽 클릭', r.out.includes('오른쪽 클릭'), r.out);
  r = await act({ click: ref('"검색칸"') }, { key: 'down', mouse: true });
  check('진짜 키', r.out.includes('진짜 ArrowDown'), r.out);
  r = await act({ drag: ref('"끌 것"'), to: ref('"놓을 곳"') });
  check('끌어 놓기', r.out.includes('놓음'), r.out);
  r = await act({ click: ref('"틀 단추"'), mouse: true });
  check('화면 밖 틀 안을 진짜 마우스로', r.out.includes('틀 진짜'), r.out);
  r = await act({ click: ref('"상품 창"') });
  console.log('스크립트가 여는 창(그냥 클릭):', r.out.replaceAll('\n', ' | ').slice(0, 300));
  if (!r.out.includes('새 상품')) r = await act({ click: ref('"상품 창"'), mouse: true });
  check('스크립트가 여는 창', r.out.includes('새 상품'), r.out);
  await act({ focus: tab });
  r = await act({ click: ref('"알림"') });
  check('알림 창의 내용과 버튼', r.out.includes('text "재고 없음"') && r.out.includes('button "확인"'), r.out);
  await act({ click: ref('button "확인"', r.out) });
  r = await act({ click: ref('"삭제 확인"') });
  check('확인 창', r.out.includes('삭제할까요?') && r.out.includes('button "취소"'), r.out);
  await act({ click: ref('button "확인"', r.out) });
  r = await pc('look', tab);
  check('확인을 누르면 이어짐', r.out.includes('text "지움"'), r.out);
} finally { await c.stop(); web.close(); }
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

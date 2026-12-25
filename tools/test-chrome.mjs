// 크롬 확장 시험: 가짜 가게를 띄우고 읽기 · 누르기 · 넣기 · 승인을 본다. node tools/test-chrome.mjs
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { sleep, start } from './chrome.mjs';

// 크롬 세 벌로 나눠 함께 돌린다
const part = process.argv[2];
if (!part) {
  const run = (n) => new Promise((done) => { const p = spawn(process.execPath, [import.meta.filename, n]); let t = ''; p.stdout.on('data', (d) => (t += d)); p.stderr.on('data', (d) => (t += d)); p.on('close', (code) => done({ t, code })); });
  const got = await Promise.all(['1', '2', '3'].map(run));
  console.log(got.map((g) => g.t.trim()).join('\n'));
  process.exit(got.some((g) => g.code) ? 1 : 0);
}
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : `\n${extra}`); };
const html = (title, body) => `<!doctype html><meta charset=utf-8><title>${title}</title><body style="font-family:sans-serif">${body}`;
const card = (i) => `<li><a href="/item?n=${i}" target="_blank"><img src="/x.png" alt="" width=40 height=40><div>상품 ${i}</div><del>9,900원</del> <strong><em>${i},500</em><i>원</i></strong><span hidden>숨은 글</span></a></li>`;
const WARES = {
  1: ['가 물티슈, 100매, 10개', '<del>12,000원</del> 45% <b>6,600원</b> (1매당 7원)'], 2: ['나 물티슈, 100매, 1개', '<b>2,100원</b> (1매당 21원)'], 3: ['다 물티슈 100매, 10개', '<i>쿠폰할인 · 2일 남음</i> <del>8,150원</del> 20% <b>6,520원</b> (1매당 7원)'],
  4: ['라 물티슈, 1개', '<b>1,700원</b>'], 5: ['마 물티슈, 100매, 10개', '<b>100원</b> (1매당 1원) 일시품절'], 6: ['바 물티슈, 80매, 5개', '<b>7,200원</b> (10매당 180원)'],
  7: ['사 물티슈, 150매, 6개', '<b>6,480원</b> (1매당 7원) 배송비 2,700원'], 8: ['알코올 75% 물티슈, 50매, 2개', '<b>5,000원</b> (1매당 50원)'], 9: ['자 물티슈, 100매, 3개', '<b>9,000원</b> (1매당 30원)'],
  11: ['가 생수 무라벨, 12개, 2L', '<b>5,610원</b> (100ml당 23원)'], 12: ['나 생수, 500ml, 20개', '<b>4,000원</b> (100ml당 40원)'], 13: ['다 생수 2L 6개', '<b>840원</b> (100ml당 7원) 배송비 4,800원'], 14: ['라 생수, 1.5L, 8개', '<b>3,000원</b> (100ml당 25원)'],
};
const ware = (i) => { const [name, price] = WARES[i] || [`추천 물티슈 ${i}, 100매, 10개`, '<b>1,000원</b> (1매당 1원)']; return `<li><a href="/vp/products/${i}?itemId=${i}0&vendorItemId=${i}00&rank=${i}" target="_blank"><img src="/x.png" alt="${name}" width=40 height=40><div>${name}</div><div>${price}</div><div>내일(토) 도착</div><span aria-label="4.5" class="Rating_x"><i></i></span> <span>(1,234)</span></a></li>`; };
const pages = {
  '/table': html('거래내역', `<table><tr><td><h2>12월 거래</h2>
    <table><thead><tr><th rowspan=2>날짜</th><th colspan=2>금액</th></tr><tr><th>출금</th><th>입금</th></tr></thead>
      <tbody><tr><td>12.01</td><td>1,200원</td><td></td></tr><tr><td>12.02</td><td></td><td>-35,000</td></tr><tr style="display:none"><td>숨김</td><td>1</td><td>2</td></tr>
      <tr><td>0012</td><td>=1+1</td><td>3.5%</td></tr></tbody></table></td></tr></table>
    <div role="grid" aria-label="잔액"><div role="row"><span role="columnheader">통장</span><span role="columnheader"></span><span role="columnheader">잔액</span></div><div role="row"><span role="gridcell"><img src="/x.png" alt="생활비 로고">생활비</span><span role="gridcell"></span><span role="gridcell"><input value="50,000"></span></div></div>
    <table><tr><td>칸 하나</td></tr></table>`),
  '/player': html('재생기', `<a href="/" title="홈"><div role="link" tabindex="0">홈으로</div></a>
    <div role="slider" aria-label="탐색" tabindex="0" aria-valuemin="0" aria-valuemax="1000" aria-valuenow="18" aria-valuetext="18초" style="width:500px;height:20px;background:#ccc"
      onpointerdown="const r=this.getBoundingClientRect(),v=Math.round((event.clientX-r.left)/r.width*1000);this.setAttribute('aria-valuenow',v);this.setAttribute('aria-valuetext',v+'초')"></div>
    <label>소리 <input type="range" min="0" max="10" value="3" oninput="out.textContent='소리 '+this.value"></label> <p id="out"></p>
    <button><span>듣기</span><i class="bar-start" style="display:inline-block;width:40%;height:4px"></i></button>
    <div id="late"></div><script>setTimeout(()=>{late.innerHTML='<p>늦게 온 글</p>'},700)</script>`),
  '/': html('가짜 가게', `<h1>가짜 가게</h1>
<form action="/search"><input name=q placeholder="상품 검색" autocomplete=off><button>검색</button></form>
<input id=react aria-label="별명"><p id=echo>별명 없음</p>
<label for=agree style="display:block">약관 동의</label><input id=agree type=checkbox style="opacity:0;position:absolute">
<select aria-label="정렬"><option>추천순</option><option>낮은 가격순</option></select><p id=sort>추천순</p>
<div contenteditable aria-label="메모" style="min-height:20px;border:1px solid"></div>
<label>비밀번호 <input type=password id=pw value=secret1></label><label>카드번호 <input id=card value=1234567890></label>
<input type=radio name=s id=r1 style="display:none" checked><label for=r1>인기순</label> <input type=radio name=s id=r2 style="display:none"><label for=r2>최저가순</label>
<ul><li><input type=radio name=v id=v1 style="position:absolute;left:-9999px;top:-9999px"><label for=v1 onclick="this.nextSibling.textContent=' 이름표가 받음'">판매량순</label><i></i></ul>
<div style="height:20px;overflow:hidden"><div style="height:20px">보이는 줄</div><div>접힌 줄</div></div><a href="/item?n=5">구매하기</a>
<button onclick="fetch('/late').then(r=>r.text()).then(t=>this.nextSibling.textContent=t)">늦은 목록</button><i></i>
<a href="/item?n=9" target=_blank onclick="event.preventDefault();setTimeout(()=>window.open(this.href),30)">막히는 링크</a>
<button class="tw-flex tw-w-[70px] tw-p-1 tw-m-2 heart-btn"><svg width=20 height=20><path d="M0 0h20v20H0z"/></svg></button>
<ul><li><label class="" style="cursor:pointer" onclick="this.classList.toggle('selected')"><i></i><span>무료배송만</span></label></ul>
<a href="/item?n=6">별점 상품 <span aria-label="4.5" class="Rating_x"><i></i><i></i></span> (825)</a> <a href="/item?n=7"><span class="rating-box"><span style="width:88%"></span></span>평 12개</a>
<div><span class="rds-radio-unchecked" style="display:inline-block;width:20px;height:20px;cursor:pointer" onclick="this.className='rds-radio-checked'"></span><div>쿠페이 머니</div></div>
<div><input id=qq style="width:40px" value=3><button>더하기</button></div>
<ul id=sorted><li>가 물건</li><li>나 물건</li><li>다 물건</li></ul><button onclick="const u=$('sorted');u.prepend(u.lastElementChild)">거꾸로</button>
<div id=fold style="cursor:pointer">더 보기</div><p id=more hidden>펼친 내용</p>
<button id=alert>알림</button><button id=trick aria-label="닫기">바로 결제하기</button><button id=buy><span>총 2개 상품 84,300원</span> 결제하기</button>
<div id=big onclick="$('paid').textContent='카드 눌림'" style="width:300px;padding:30px 0;text-align:center"><p>특가 상품</p><button onclick="event.stopPropagation();$('paid').textContent='속음'">바로 구매하기</button><p>내일 도착</p></div>
<dl><dt>상품명</dt><dd>25W 충전기</dd><dt>총 결제금액</dt><dd id=sum>84,300원</dd></dl><p id=paid>결제 0</p>
<my-box></my-box><iframe src="/frame" width=400 height=90></iframe>
<div style="height:3000px"></div><button id=low>맨 아래 단추</button><p id=lowout>아직</p>
<script>
const $=(i)=>document.getElementById(i);
// React처럼 값이 바뀐 줄 모르면 무시하는 칸
{const el=$('react'),d=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value');let last='';
Object.defineProperty(el,'value',{get(){return d.get.call(this)},set(v){last=v;d.set.call(this,v)}});
el.addEventListener('input',()=>{const v=d.get.call(el);if(v!==last){last=v;$('echo').textContent='별명 '+v}})}
document.querySelector('select').onchange=(e)=>$('sort').textContent='고른 것 '+e.target.value;
$('fold').addEventListener('click',()=>$('more').hidden=!$('more').hidden);
$('alert').onclick=()=>{alert('안녕');$('paid').textContent='알림 뒤'};
let n=0;$('buy').onclick=()=>$('paid').textContent='결제 '+(++n);$('trick').onclick=()=>$('paid').textContent='속음';
$('low').onclick=()=>setTimeout(()=>$('lowout').textContent='맨 아래 됨',200);
customElements.define('my-box',class extends HTMLElement{connectedCallback(){const r=this.attachShadow({mode:'closed'});r.innerHTML='<button>그림자 단추</button><b></b>';r.querySelector('button').onclick=()=>r.querySelector('b').textContent='그림자 눌림'}});
</script>`),
  '/frame': html('틀', `<button onclick="this.nextSibling.textContent='틀 눌림'">틀 단추</button><b></b>`),
  '/modal': html('덮인 가게', `<button onclick="document.title='뚫림'">뒤 단추</button><div id=m style="position:fixed;inset:0;background:#fff9"><p>쿠폰 받으세요</p><button onclick="m.remove()">팝업 닫기</button></div>`),
  '/item': (u) => html(`상품 ${u.searchParams.get('n')}`, `<h1>상품 ${u.searchParams.get('n')}</h1><button>장바구니 담기</button>`),
  '/search': (u) => html('검색 결과', `<h2>'${u.searchParams.get('q')}' 검색 결과</h2><ul>${Array.from({ length: 400 }, (_, i) => card(i + 1)).join('')}</ul>`),
  // 1쪽과 2쪽에 같은 상품(3번)이 있고, 추천 띠의 상품(99번)이 가장 싸다
  '/np/search': (u) => html('쿠팡 흉내', `<ul><li><a href="/">홈</a><li><a href="/">찜</a><li><a href="/">내 쇼핑</a><li><a href="/">장바구니</a></ul><h2>'${u.searchParams.get('q')}' 검색결과</h2>
    <ul>${(u.searchParams.get('q') === '생수' ? [11, 12, 13, 14] : u.searchParams.get('page') === '1' ? [1, 2, 3, 4, 5] : [3, 6, 7, 8, 9]).map((i) => ware(i)).join('')}</ul><h2>함께 본 상품</h2><ul>${(u.searchParams.get('q') === '생수' ? [] : [99, 98, 97, 96]).map((i) => ware(i)).join('')}</ul>`),
  '/pop': html('창 여는 가게', `<button onclick="setTimeout(()=>window.open('/item?n=77'),50)">상품 창</button>`),
  '/shop/cart': html('장바구니', `<button onclick="this.nextSibling.textContent=' 주문서로'">총 1개 상품 구매하기</button><i></i><button onclick="this.nextSibling.textContent=' 결제됨'">바로 결제하기</button><i></i>`),
  '/spa': html('바뀌는 가게', `<p id=clock>시계 0</p><div id=box>처음 글</div>
    <button onclick="box.innerHTML='<p>바로 온 글</p>'">바로</button><button onclick="box.innerHTML='<p>받는 중</p>';fetch('/late').then(r=>r.text()).then(t=>box.textContent=t)">뼈대부터</button>
    <button onclick="this.className='on';setTimeout(()=>box.innerHTML='<p>타이머 글</p>',400)">타이머로</button>
    <button onclick="box.innerHTML='<p>껍데기</p>';document.head.append(Object.assign(document.createElement('script'),{src:'/chunk.js'}))">조각으로</button>
    <script>let n=0;setInterval(()=>clock.textContent='시계 '+(++n),500)</script>`),
  '/slow': html('느린 페이지', '<p>다 왔음</p>'),
};
const web = http.createServer(async (q, r) => {
  const u = new URL(q.url, 'http://x'), p = pages[u.pathname];
  if (u.pathname === '/slow') await sleep(1200);
  if (u.pathname === '/chunk.js') { await sleep(700); r.setHeader('content-type', 'text/javascript'); return r.end("box.innerHTML='<p>조각에서 온 글</p>'"); }
  if (u.pathname === '/late') { await sleep(1800); return r.end('늦게 온 내용'); }
  r.writeHead(p ? 200 : 404, { 'content-type': 'text/html' }).end(typeof p === 'function' ? p(u) : p || '');
});
await new Promise((r) => web.listen(0, '127.0.0.1', r));
const URL0 = `http://127.0.0.1:${web.address().port}`;
const c = await start({ tag: `test${part}` }), { pc, act } = c;
let r, o = '';
const ref = (t, all = o) => all.split('\n').find((l) => l.includes(t))?.split(' ')[0];
try {
  check('확장 연결', (await pc('status')).out.includes('크롬 연결됨'), (await pc('status')).out);
  if (part === '3') {
  // 되풀이되는 목록과 그 위에 얹은 명령
  r = await act({ open: `${URL0}/np/search?q=물티슈&page=1` });
  r = await pc('table', r.out.match(/\bt\d+/)[0]);
  check('되풀이되는 목록도 표로, 메뉴는 뺌', r.out.includes("1. '물티슈' 검색결과: 목록 6줄 2칸 | 가 물티슈") && r.out.includes('2. 함께 본 상품: 목록 5줄 2칸') && !r.out.includes('3.'), r.out);
  r = await pc('쿠팡', '물티슈', '--pages', '2', '--top', '4', '--site', URL0);
  check('쿠팡: 추천 · 품절 · 겹친 것을 빼고 배송비까지 넣은 단가 순서로', r.code === 0 && r.out.split(/\r?\n/).filter((l) => !l.startsWith('   ')).join('\n') === ['물티슈: 2쪽에서 8개, 1매당 싼 순서 (단위가 다른 1개는 뺌)', '1. 6.5원 | 6,520원 | 다 물티슈 100매, 10개 | ★4.5 (1,234) | 내일(토) 도착', '2. 6.6원 | 6,600원 | 가 물티슈, 100매, 10개 | ★4.5 (1,234) | 내일(토) 도착', '3. 10.2원 | 6,480원 + 배송비 2,700원 | 사 물티슈, 150매, 6개 | ★4.5 (1,234) | 내일(토) 도착', '4. 18.0원 | 7,200원 | 바 물티슈, 80매, 5개 | ★4.5 (1,234) | 내일(토) 도착'].join('\n') && r.out.includes(`${URL0.replace('http:', 'https:')}/vp/products/3?itemId=30&vendorItemId=300`), r.out);
  r = await pc('쿠팡', '생수', '--pages', '1', '--site', URL0);
  check('쿠팡: 용량으로 나눈 단가', r.out.startsWith('생수: 1쪽에서 4개, 100ml당 싼 순서') && r.out.includes('1. 23.4원 | 5,610원 |') && r.out.includes('2. 25.0원') && r.out.includes('3. 40.0원') && r.out.includes('4. 47.0원 | 840원 + 배송비 4,800원'), r.out);
  check('쿠팡: 연 탭을 닫음', (await pc('look')).out.split('쿠팡 흉내').length === 2, (await pc('look')).out);
  r = await pc('쿠팡', '물티슈', '--pages', '1', '--top', '2', '--sheet', '물티슈', '--site', URL0);
  const kept = (await pc('sheet', '물티슈')).out;
  check('쿠팡: 결과 표에 넣기', r.out.includes('물티슈: 이제 2줄') && !r.out.includes('/vp/') && kept.includes('상품 | 가격 | 1매당 | 평점 | 리뷰 | 링크') && kept.includes('다 물티슈 100매, 10개 | 6520 | 6.5 | 4.5 | 1234 | https://'), `${r.out}\n${kept}`);
  r = await pc('쿠팡', '물티슈', '--pages', '1', '--site', `${URL0}/slow?`);
  check('쿠팡: 못 찾으면 알림', r.code !== 0 && r.out.includes('상품을 못 찾음'), JSON.stringify(r));
  } else if (part === '1') {
  r = await act({ open: `${URL0}/` });
  const tab = r.out.match(/\bt\d+/)?.[0];
  check('주소 열기', r.code === 0 && r.out.includes('가짜 가게'), r.out);
  check('목록에 탭이 보임', (await pc('look')).out.includes(`${tab} chrome "가짜 가게" 127.0.0.1`), (await pc('look')).out);
  r = await pc('look', '가짜 가게');
  o = r.out;
  check('제목으로 탭 찾기', o.startsWith(tab), o);
  check('요소 읽기', ['title "가짜 가게"', 'edit "상품 검색"', 'button "검색"', 'check "약관 동의"', 'combo "정렬" = "추천순"', 'edit "메모"', 'button "더 보기"', 'button "그림자 단추"', 'button "틀 단추"', 'button "맨 아래 단추"'].every((t) => o.includes(t)), o);
  check('숨은 것과 비밀은 안 읽음', !/펼친 내용|secret1|1234567890/.test(o) && /비밀번호" \[직접 입력\]/.test(o) && /카드번호" \[직접 입력\]/.test(o), o);

  r = await act({ set: ref('"별명"'), text: '홍길동' });
  check('React 칸에 넣기', r.out.includes('별명 홍길동'), r.out);
  r = await act({ type: ' 둘째', into: ref('"별명"') });
  check('이어서 치기', r.out.includes('별명 홍길동 둘째'), r.out);
  r = await act({ type: '첫 줄 - 메모!', into: ref('edit "메모"') });
  check('글 상자에 치기', r.code === 0 && r.out.includes('= "첫 줄 - 메모!"'), r.out);
  r = await act({ set: ref('"정렬"'), text: '낮은 가격' });
  check('고르기', r.out.includes('고른 것 낮은 가격순'), r.out);
  r = await act({ set: ref('"정렬"'), text: '없는 것' });
  check('없는 선택지면 있는 것을 알려 줌', r.code !== 0 && r.out.includes('추천순 | 낮은 가격순'), r.out);
  r = await act({ click: ref('check "약관 동의"') });
  check('숨긴 체크 상자 켜기', r.out.includes('check "약관 동의" [켜짐]'), r.out);
  check('이름표만 있는 고르기', o.includes('radio "인기순" [켜짐]') && o.includes('radio "최저가순"\n') && o.includes('보이는 줄') && !o.includes('접힌 줄'), o);
  r = await act({ click: ref('"최저가순"') });
  check('이름표를 눌러 고르기', r.out.includes('radio "최저가순" [켜짐]'), r.out);
  r = await act({ click: ref('radio "판매량순"') });
  check('화면 밖으로 치운 칸을 이름표로 누르기', r.out.includes('radio "판매량순" [켜짐]') && r.out.includes('이름표가 받음'), r.out);
  check('이름 없는 버튼의 실마리', o.includes('button [이름 없음: heart-btn 아이콘]'), o);
  check('별점', o.includes('link "별점 상품 ★4.5 (825)"') && o.includes('link "★4.4 평 12개"'), o);
  r = await act({ click: ref('"무료배송만"') });
  check('모양으로만 켜지는 필터', o.includes('button "무료배송만"\n') && r.out.includes('button "무료배송만" [선택]'), r.out);
  r = await act({ click: ref('radio "쿠페이 머니"') });
  check('그림으로 그린 라디오', o.includes('edit [이름 없음: qq 더하기 옆]') && o.includes('radio "쿠페이 머니"\n') && r.out.includes('radio "쿠페이 머니" [켜짐]'), r.out);
  r = await act({ click: ref('"늦은 목록"') });
  check('통신이 끝날 때까지 기다림', r.out.includes('늦게 온 내용'), r.out);
  r = await act({ click: ref('"막히는 링크"') });
  check('팝업으로 막히는 새 탭 링크도 열림', r.out.includes('새 탭 t') && r.out.includes('title "상품 9"') && (await pc('look')).out.split('"상품 9"').length === 2, r.out);
  r = await act({ click: ref('"더 보기"') });
  check('손 모양 단추', r.out.includes('펼친 내용'), r.out);
  r = await act({ click: ref('그림자 단추') }, { click: ref('틀 단추') });
  check('그림자 DOM과 틀 안', r.out.includes('그림자 눌림') && r.out.includes('틀 눌림'), r.out);
  r = await act({ click: ref('맨 아래 단추') }, { wait_for: '맨 아래 됨' });
  check('화면 밖 단추와 기다리기', r.code === 0 && r.out.includes('text "맨 아래 됨"'), r.out);

  for (const [n, s] of [['비밀번호 칸', { type: 'x', into: ref('"비밀번호"') }], ['카드번호 칸', { set: ref('"카드번호"'), text: '1' }]]) {
    r = await act(s);
    check(`${n}은 거절`, r.code !== 0 && r.out.includes('직접 입력'), r.out);
  }

  // 승인
  r = await act({ click: ref('84,300원 결제하기') });
  const code = r.out.match(/\[(\w{4})\]/)?.[1];
  check('결제 단추에서 멈춤', r.code !== 0 && !!code && r.out.includes('총 결제금액: 84,300원') && r.out.includes('상품명: 25W 충전기') && r.out.includes('127.0.0.1'), r.out);
  check('멈춘 동안 안 눌림', (await pc('look', tab, '--find', '결제 0')).out.includes('결제 0'));
  r = await act({ click: ref('바로 결제하기') });
  check('이름을 속인 단추도 멈춤', r.code !== 0 && r.out.includes('승인 필요') && !r.out.includes('속음'), r.out);
  r = await act({ click: ref('button "거꾸로"') });
  check('차례만 바뀐 것도 알려 줌', r.out.includes('차례가 바뀜') && /다 물건"\n.*가 물건"/.test(r.out), r.out);
  r = await act({ drag: ref('84,300원 결제하기'), to: ref('늦은 목록') });
  check('끌기로도 못 비켜 감', r.code !== 0 && r.out.includes('승인 필요'), r.out);
  const big = (await pc('look', tab, '--find', '특가 상품')).out;
  r = await act({ click: ref('특가 상품', big) });
  check('카드 가운데의 구매 단추가 눌릴 자리면 물음', r.code !== 0 && r.out.includes('승인 필요') || r.out.includes('카드 눌림'), big + r.out);
  check('구매 단추는 안 눌림', !(await pc('look', tab, '--find', '속음')).out.includes('속음'));
  const code2 = (await act({ click: ref('84,300원 결제하기') })).out.match(/\[(\w{4})\]/)[1];
  r = await pc('approve', code2, '응');
  check('승인하면 한 번 눌림', r.code === 0 && r.out.includes('결제 1'), r.out);
  check('같은 승인 다시 못 씀', (await pc('approve', code2, '응')).code !== 0);

  r = await act({ open: `${URL0}/` });
  r = await act({ click: ref('link "구매하기"', r.out) });
  check('상품으로 가는 「구매하기」 링크는 안 물음', r.code === 0 && r.out.includes('title "상품 5"'), r.out);
  r = await act({ open: `${URL0}/shop/cart` });
  const cart = r.out;
  r = await act({ click: ref('"총 1개 상품 구매하기"', cart) });
  check('장바구니의 「구매하기」는 안 물음', r.code === 0 && r.out.includes('주문서로'), r.out);
  r = await act({ click: ref('"바로 결제하기"', cart) });
  check('장바구니라도 결제는 물음', r.code !== 0 && r.out.includes('승인 필요') && !r.out.includes('결제됨'), r.out);
  } else {
  // 검색: Enter로 보내기, 긴 결과, 새 탭으로 열리는 상품
  r = await act({ open: `${URL0}/` });
  const t2 = r.out.match(/\bt\d+/)[0], o2 = (await pc('look', t2)).out;
  r = await act({ type: '충전기', into: ref('상품 검색', o2) }, { key: 'enter' });
  check('Enter로 검색', r.out.includes("'충전기' 검색 결과") && /아래로 \d+개/.test(r.out), r.out.slice(0, 600));
  check('상품 이름과 가격이 한 줄', r.out.includes('link "상품 3 9,900원 3,500원"'), r.out.slice(0, 600));
  r = await act({ scroll: t2, amount: 100 });
  const o3 = (await pc('look', t2)).out;
  check('내려가면 그 자리부터 보임', /위로 \d+개/.test(o3), o3.slice(0, 400));
  check('좁혀 찾기', (await pc('look', t2, '--find', '상품 377 ')).out.split('\n').length === 2);
  r = await act({ click: ref('"상품 3 ', (await pc('look', t2, '--find', '상품 3 ')).out) });
  const t3 = r.out.match(/새 탭 (t\d+)/)?.[1];
  check('새 탭으로 열린 상품을 따라감', !!t3 && r.out.includes('title "상품 3"') && r.out.includes('장바구니 담기'), r.out.slice(0, 600));
  r = await act({ key: 'ctrl+w', in: t3 || 't99' });
  check('탭 닫기', !(await pc('look')).out.includes('"상품 3"'), r.out);
  r = await act({ key: 'alt+left', in: t2 });
  check('뒤로', r.out.includes('title "가짜 가게"'), r.out.slice(0, 300));
  r = await act({ open: `${URL0}/slow`, in: t2 });
  check('느린 페이지를 기다림', r.out.includes('다 왔음'), r.out);
  check('바뀐 페이지의 옛 번호 거절', (await act({ click: ref('검색"', o2) })).out.includes('look을 다시'));

  r = await act({ open: `${URL0}/modal`, in: t2 });
  const o4 = r.out;
  r = await act({ click: ref('뒤 단추', o4) });
  check('떠 있는 창 표시', o4.includes('dialog "쿠폰 받으세요 팝업 닫기" [위에 뜬 창]') && !o2.includes('위에 뜬 창'), o4);
  check('팝업에 덮인 단추는 안 누름', r.code !== 0 && r.out.includes('가려짐') && !r.out.includes('뚫림'), r.out);
  r = await act({ click: ref('button "팝업 닫기"', o4) }, { click: ref('뒤 단추', o4) });
  check('팝업을 닫으면 눌림', r.code === 0 && r.out.includes('t2') || r.out.includes('뚫림') || (await pc('look')).out.includes('뚫림'), r.out);

  r = await act({ open: `${URL0}/player`, in: t2 });
  const o6 = r.out;
  check('겹친 링크는 한 번만', o6.split('\n').filter((l) => /link "홈/.test(l)).length === 1, o6);
  check('슬라이더 값', o6.includes('slider "탐색" = "18초"') && /slider "소리" = "3"/.test(o6), o6);
  check('막대는 별점이 아님', o6.includes('button "듣기"'), o6);
  check('뒤에 있는 탭에서 늦게 뜨는 글을 기다림', o6.includes('늦게 온 글'), o6);
  r = await act({ set: ref('"탐색"', o6), text: '5:00' }, { set: ref('"소리"', o6), text: '7' });
  check('슬라이더 옮기기', /"탐색" = "(29\d|30\d)초"/.test(r.out) && r.out.includes('소리 7'), r.out);
  check('슬라이더에 글은 거절', (await act({ set: ref('"탐색"', o6), text: '많이' })).code !== 0);

  // 뒤에 있는 탭: 새 글이 와서 멎었으면 바로, 아니면 늦게 올 것을 기다린다
  const spa = (await act({ open: `${URL0}/spa`, in: t2 })).out, took = (o) => +(o.match(/확인 (\d+)ms/)?.[1] ?? 9999);
  await sleep(1200);
  r = await act({ click: ref('"바로"', spa) });
  check('바로 바뀐 화면은 바로 넘어감', r.out.includes('바로 온 글') && took(r.out) < 900, r.out);
  r = await act({ click: ref('"뼈대부터"', spa) });
  check('뼈대가 먼저 떠도 내용까지 기다림', r.out.includes('늦게 온 내용'), r.out);
  r = await act({ click: ref('"조각으로"', spa) });
  check('나중에 받는 스크립트까지 기다림', r.out.includes('조각에서 온 글'), r.out);
  r = await act({ click: ref('"타이머로"', spa) });
  check('시계가 움직여도 늦게 오는 글을 기다림', r.out.includes('타이머 글'), r.out);
  const from = Date.now();
  r = await act({ click: 'button "없는 단추"', in: t2 });
  check('없는 것을 오래 찾지 않음', r.code !== 0 && r.out.includes('없음') && Date.now() - from < 5000, `${Date.now() - from}ms ${r.out}`);
  r = await act({ open: `${URL0}/pop`, in: t2 });
  r = await act({ click: ref('상품 창', r.out) });
  console.log('스크립트로 여는 창:', r.out.replaceAll('\n', ' | ').slice(0, 300));
  await act({ open: `${URL0}/modal`, in: t2 });

  const png = path.join(c.tmp, 'a.png');
  r = await pc('shot', t2, png);
  check('탭 찍기', r.code === 0 && fs.statSync(png).size > 1000, r.out);
  check('위험한 주소는 안 엶', (await act({ open: 'https://x', in: 'w1' })).code !== 0);

  // 같은 일을 MCP로
  const m = c.mcp(), hi = (await m.ask('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 't', version: '1' } })).result;
  m.note('notifications/initialized');
  const list = (await m.ask('tools/list')).result.tools.map((t) => t.name).join();
  check('MCP 인사와 도구 목록', hi.protocolVersion === '2025-06-18' && hi.capabilities.tools && list === 'look,do,shot,wait,hand,save,sheet,approve,run', JSON.stringify([hi, list]));
  r = await m.tool('do', { steps: [{ open: `${URL0}/` }] });
  const o5 = r.content[0].text;
  check('MCP로 열고 읽기', !r.isError && o5.includes('title "가짜 가게"'), o5);
  r = await m.tool('do', { steps: [{ click: ref('84,300원 결제하기', o5) }] });
  const code5 = r.content[0].text.match(/\[(\w{4})\]/)?.[1];
  const waiting = m.tool('wait', { code: code5, secs: 20 });
  await sleep(200);
  // 기다리는 동안에도 읽을 수 있고, 읽어도 승인 요청은 살아 있다
  const seen = (await m.tool('look', { target: o5.match(/\bt\d+/)[0], find: '결제 0' })).content[0].text;
  const ok = await m.tool('approve', { code: code5, note: '응' });
  check('MCP로 승인하고 기다린 쪽도 결과를 받음', r.isError && seen.includes('결제 0') && !ok.isError && ok.content[0].text.includes('결제 1') && (await waiting).content[0].text.includes('결제 1'), JSON.stringify([r, ok]));
  r = await m.tool('shot', { target: '가짜 가게' });
  check('MCP로 찍기', r.content[1]?.type === 'image' && Buffer.from(r.content[1].data, 'base64').subarray(1, 4).toString() === 'PNG', JSON.stringify(r).slice(0, 200));
  check('MCP 잘못된 부탁', (await m.tool('do', { steps: [{ clik: 'e1' }] })).isError && (await m.tool('nope')).isError && (await m.ask('x/y')).error?.code === -32601);

  // 추가 기능
  await act({ open: `${URL0}/table`, in: t2 });
  r = await pc('table', t2);
  check('표 목록', r.code === 0 && r.out.includes('1. 12월 거래: 5줄 3칸') && r.out.includes('2. 잔액: 2줄 2칸') && !r.out.includes('3.'), r.out);
  const xlsx = path.join(c.tmp, '표 저장.xlsx'), csv = path.join(c.tmp, 'a.csv');
  r = await pc('table', t2, xlsx);
  const back = spawnSync('python', ['-X', 'utf8', '-c', "import sys,json,openpyxl;b=openpyxl.load_workbook(sys.argv[1]);print(json.dumps([[s.title,[[c.value for c in r] for r in s]] for s in b],ensure_ascii=False))", xlsx], { encoding: 'utf8' }).stdout.trim();
  check('엑셀로 저장', r.code === 0 && back === JSON.stringify([['12월 거래', [['날짜', '금액', '금액'], ['날짜', '출금', '입금'], [12.01, 1200, null], [12.02, null, -35000], ['0012', '=1+1', 0.035]]], ['잔액', [['통장', '잔액'], ['생활비', 50000]]]]).replaceAll(',', ', '), `${r.out}\n${back}`);
  check('있는 파일은 안 덮어씀', (await pc('table', t2, xlsx)).out.includes('이미 있는 파일'));
  const run = async (args) => (await m.tool('run', { name: 'table', args }));
  r = await run([t2, csv, '--n', '1']);
  check('MCP로 추가 기능', !r.isError && fs.readFileSync(csv, 'utf8').includes("0012,'=1+1,3.5%"), JSON.stringify(r));
  check('추가 기능의 실패', (await run(['없는탭'])).isError && (await m.tool('run', { name: '../table' })).isError);
  fs.writeFileSync(path.join(c.env.PC_COMMANDS, 'who.py'), '"""권한 보기"""\nimport ctypes,sys\nprint("관리자" if ctypes.windll.shell32.IsUserAnAdmin() else "보통", *sys.argv[1:], sep="|")\nsys.exit(3)\n');
  r = await pc('who', 'a b', 'c"d', 'e\\');
  check('파일을 넣으면 명령이 되고 관리자 권한은 없음', r.code === 3 && r.out === '보통|a b|c"d|e\\', JSON.stringify(r));

  // 확장을 다시 읽어도 이어짐
  r = await pc('reload');
  check('확장 다시 읽기', r.code === 0, r.out);
  r = await pc('look', '거래내역');
  check('다시 읽은 뒤에도 읽힘', r.code === 0 && r.out.includes('12월 거래'), r.out);
  const times = [];
  for (let i = 0; i < 5; i++) { const s = performance.now(); await pc('look', t2); times.push(Math.round(performance.now() - s)); }
  console.log('look 걸린 시간(ms):', times.join(' '));
  }
} finally {
  await c.stop();
  web.close();
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);

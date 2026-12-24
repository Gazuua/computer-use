'use strict';
// 화면은 앱(pcApp)이 가진 상태를 그리기만 한다. PC 화면에서 온 글은 글로만 넣는다 (innerHTML 은 아이콘에만).
const ICON = {
  check: '<path d="m3.5 8.5 3 3 6-7"/>',
  settings: '<circle cx="8" cy="8" r="2"/><circle cx="8" cy="8" r="4.6"/><path d="M8 1.6v1.8M8 12.6v1.8M1.6 8h1.8M12.6 8h1.8M3.5 3.5l1.2 1.2M11.3 11.3l1.2 1.2M3.5 12.5l1.2-1.2M11.3 4.7l1.2-1.2"/>',
  right: '<path d="M6 3.5 10.5 8 6 12.5"/>',
  bell: '<path d="M4 11.2V7.3a4 4 0 0 1 8 0v3.9l1.2 1.3H2.8z"/><path d="M6.6 14h2.8"/>',
  power: '<path d="M8 2.3v5.5"/><path d="M4.6 4.9a5 5 0 1 0 6.8 0"/>',
  info: '<circle cx="8" cy="8" r="6.2"/><path d="M8 7.2v4"/><circle cx="8" cy="5" r=".6" fill="currentColor"/>',
  phone: '<rect x="4" y="1.800" width="8" height="12.400" rx="1.400"/><circle cx="8" cy="8" r="1.400"/>',
  link: '<rect x="2" y="3" width="12" height="8" rx="1.2"/><path d="M6 13.5h4M8 11v2.5"/>',
  close: '<path d="m4 4 8 8M12 4l-8 8"/>',
  screen: '<rect x="1.8" y="2.8" width="12.4" height="8.4" rx="1.2"/><path d="M5.5 13.6h5M8 11.2v2.4"/><path d="m7 5.200 3.200 1.800L7 8.800z"/>',
  keyboard: '<rect x="1.5" y="3.8" width="13" height="8.4" rx="1.4"/><path d="M4.200 6.600h.01M6.700 6.600h.01M9.300 6.600h.01M11.800 6.600h.01M5 9.500h6"/>',
  back: '<path d="M9.800 3.500 5.300 8l4.500 4.500"/>',
  reload: '<path d="M13 8a5 5 0 1 1-1.500-3.560"/><path d="M13.200 2.300v2.700h-2.700"/>',
  width: '<path d="M1.800 3v10M14.200 3v10M4.200 8h7.600M6.200 6 4.200 8l2 2M9.800 6l2 2-2 2"/>',
  windows: '<rect x="1.800" y="4.800" width="8.700" height="8.200" rx="1.200"/><path d="M5 4.800V4A1.200 1.200 0 0 1 6.200 2.800H13A1.200 1.200 0 0 1 14.200 4v5.600a1.200 1.200 0 0 1-1.200 1.200h-2.500"/>',
  table: '<rect x="2" y="2.800" width="12" height="10.400" rx="1.200"/><path d="M2 6.300h12M2 9.800h12M6.200 6.300v6.900"/>',
  finger: '<path d="M4.2 5.2a4.8 4.8 0 0 1 8.6 2.9c0 1.6-.1 2.8-.4 4M3.3 7.6c-.1 1.5-.2 2.4-.7 3.5M5.6 8a2.4 2.4 0 0 1 4.8 0c0 2.3-.2 3.9-.8 5.7M8 8c0 2.4-.4 4.2-1.3 6M5.5 10.2c-.1 1.1-.4 2-.8 2.900"/>',
};
const $ = (tag, cls, ...kids) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  for (const k of kids) if (k !== null && k !== undefined && k !== false) e.append(k);
  return e;
};
const icon = (n) => { const t = document.createElement('template'); t.innerHTML = `<svg class="hqi" viewBox="0 0 16 16" aria-hidden="true">${ICON[n]}</svg>`; return t.content.firstChild; };
const btn = (cls, fn, ...kids) => { const b = $('button', cls, ...kids); b.type = 'button'; b.onclick = fn; return b; };

const LINK = { ok: '연결됨', ts: 'Tailscale 꺼짐', pc: 'PC에 못 닿음', eng: '엔진 꺼짐', wait: '연결 중', off: '꺼짐' };
const END = { 승인: ['l-run', 'w-run'], 완료: ['l-run', 'w-run'], 그만둠: ['l-idle', 'w-idle'], 거절: ['l-idle', 'w-idle'], 취소: ['l-idle', 'w-idle'], 만료: ['l-idle', 'w-idle'], '다시 확인': ['l-ask', 'w-ask'], 실패: ['l-bad', 'w-bad'] };

let tab = 'ask', busy = '', timer = 0;
const read = () => { try { return JSON.parse(pcApp.state()); } catch { return {}; } };
const clock = (ms) => { const d = new Date(ms); return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`; };
const day = (ms) => { const d = new Date(ms), n = new Date(); return d.toDateString() === n.toDateString() ? clock(ms) : `${d.getMonth() + 1}-${String(d.getDate()).padStart(2, '0')} ${clock(ms)}`; };
const left = (until) => { const s = Math.max(0, Math.ceil((until - Date.now()) / 1000)); return s >= 60 ? `${Math.floor(s / 60)}분 남음` : `${s}초 남음`; };
const pair = (d) => `${d.slice(0, 4)} ${d.slice(4)}`;

function toast(text) {
  const t = document.getElementById('toast');
  t.textContent = text;
  t.classList.add('show');
  clearTimeout(timer);
  timer = setTimeout(() => t.classList.remove('show'), 2600);
}

function askCard(o, s) {
  let b;
  try { b = JSON.parse(o.body); } catch { return null; }
  const facts = $('ul', 'facts');
  for (const f of b.facts) {
    // 「받는 분: 김철수」 · 「총 결제금액 84,300원」 → 이름과 값
    const m = f.match(/^(.{1,20}?): (.+)$/) || f.match(/^(\D{1,20}?)\s+([+\-−]?\s?[₩$]?\d[\d,.]*\s?(?:원|KRW|USD)?)$/);
    facts.append(m ? $('li', '', $('span', 'k', m[1]), $('span', 'v num', m[2])) : $('li', '', $('span', 'v num', f)));
  }
  const mine = s.key?.digits && s.key.digits === s.phone, wait = busy === o.code;
  const t = o.until ? $('span', 't num', left(o.until)) : null;
  if (t) t.dataset.until = o.until;
  const no = btn('big no', () => { busy = o.code; pcApp.deny(o.code); draw(); }, '거절');
  const yes = btn('big main', () => { pcApp.approve(o.code); }, icon('finger'), '승인');
  no.disabled = yes.disabled = wait;
  return $('section', 'card', $('div', 'ask-h', $('span', 'lamp l-ask'), $('span', 'w-ask', '승인 대기'), t),
    $('h2', 'ask-w', b.what), $('p', 'ask-p', b.place), b.facts.length ? facts : null,
    $('div', 'acts', no, mine ? yes : null));
}

/** 내가 PC 화면에서 직접 할 일 */
function handCard(o) {
  let b;
  try { b = JSON.parse(o.body); } catch { return null; }
  const no = btn('big', () => { busy = o.code; pcApp.deny(o.code); draw(); }, '안 함'), yes = btn('big main', () => Hand.open(o.code, b.what), icon('screen'), '열기');
  no.disabled = yes.disabled = busy === o.code;
  return $('section', 'card', $('div', 'ask-h', $('span', 'lamp l-ask'), $('span', 'w-ask', '직접 할 일')), $('h2', 'ask-w', b.what), $('p', 'ask-p', b.place), $('div', 'acts', no, yes));
}

function issues(s) {
  const out = [];
  const line = (lamp, word, sub, end) => $('div', 'warn', $('span', 'lamp ' + lamp), $('span', lamp === 'l-bad' ? 'w-bad' : 'w-ask', word), $('span', 's num', sub), end);
  if (s.key?.err) out.push(line('l-bad', '화면 잠금 없음', '', btn('btn', () => pcApp.lock(), '설정')));
  else if (s.key?.digits && s.link === 'ok' && s.phone !== s.key.digits) out.push(line('l-ask', '등록 전', `확인 번호 ${pair(s.key.digits)}`));
  if (!s.notify) out.push(line('l-ask', '알림 꺼짐', '', btn('btn', () => pcApp.permit(), '켜기')));
  return out;
}

function askPage(s) {
  const out = [], iss = issues(s), rows = s.recent || [];
  if (iss.length) out.push($('section', 'card', ...iss));
  const hand = s.hand && isMine(s) && handCard(s.hand), open = (s.opens || []).map((o) => askCard(o, s)).filter(Boolean);
  out.push(...open);
  if (hand) out.push(hand);
  if (!open.length && !hand) out.push($('section', 'card', $('div', 'none', $('span', 'lamp l-idle'), '승인할 것 없음')));
  if (rows.length) {
    out.push($('section', 'card', $('h3', 'sec', '기록 ', $('i', 'num', String(rows.length))), ...rows.map((r) => {
      const [l, w] = END[r.end] || END.실패;
      return $('div', 'row', $('span', 'lamp ' + l), $('span', 'n', r.what), $('span', 'e ' + w, r.end), $('span', 'p', r.place), $('span', 'd num', day(r.at)));
    })));
  }
  return out;
}

const isMine = (s) => !!s.key?.digits && s.key.digits === s.phone;

function screenPage(s) {
  const hand = s.hand && isMine(s) && handCard(s.hand), go = btn('big main wide', () => Hand.open('', 'PC 화면'), icon('screen'), s.live ? '이어서 열기' : 'PC 화면 열기');
  go.disabled = !isMine(s) || s.link !== 'ok';
  return [hand || null, $('section', 'card', isMine(s) ? null : $('div', 'none', $('span', 'lamp l-idle'), '이 폰을 등록해야 열 수 있음'), go)].filter(Boolean);
}

function setPage(s) {
  const get = (what) => { const b = btn('btn num', () => pcApp.update(what), s.get >= 0 && s.what === what ? `받는 중 ${s.get}%` : '받기'); b.disabled = s.get >= 0; return b; };
  const row = (ic, name, val, end, cls = '') => $('div', 'set', icon(ic), $('span', 'n', name), $('span', 'v num ' + cls, val), end);
  const mine = s.key?.digits && s.key.digits === s.phone;
  return [$('section', '',
    row('link', 'PC', LINK[s.link] || '', s.link !== 'ok' && btn('btn', () => pcApp.retry(), '다시')),
    row('finger', '이 폰', s.key?.err ? '화면 잠금 없음' : mine ? '등록됨' : s.key?.digits ? pair(s.key.digits) : '', null, mine || s.key?.err ? '' : 'code'),
    row('bell', '알림', s.notify ? '켜짐' : '꺼짐', !s.notify && btn('btn', () => pcApp.permit(), '켜기')),
    row('power', '배터리 제한', s.battery ? '없음' : '있음', !s.battery && btn('btn', () => pcApp.battery(), '풀기')),
    row('info', '버전', s.version || '', s.app > s.code && get('app')),
    (s.ctl > 0 || s.ctlHas) && row('phone', '폰 조작 앱', s.ctlHas?.version || '없음', s.ctl > (s.ctlHas?.code || 0) ? get('ctl') : btn('btn', () => pcApp.openCtl(), '열기')))];
}

function draw() {
  const s = read(), root = document.getElementById('app'), key = tab === 'data' ? Data.key() : tab, over = root.querySelector(':scope > .rv-dim');
  document.documentElement.dataset.theme = s.dark ? 'dark' : 'light';
  document.documentElement.style.setProperty('--fs-k', s.scale || 1);
  if (busy && !s.opens?.some((o) => o.code === busy) && s.hand?.code !== busy) busy = '';
  const old = root.querySelector('.ph-body'), top = old && old.dataset.tab === key ? old.scrollTop : 0, side = root.querySelector('.chips')?.scrollLeft || 0;
  const body = $('main', 'ph-body', ...(tab === 'ask' ? askPage(s) : tab === 'screen' ? screenPage(s) : tab === 'data' ? Data.page() : setPage(s)));
  body.dataset.tab = key;
  const good = s.link === 'ok', link = $('span', 'link' + (good || s.link === 'wait' ? '' : ' bad'), $('span', 'lamp ' + (good ? 'l-run' : s.link === 'wait' ? 'l-idle' : 'l-bad')), good ? null : LINK[s.link]);
  link.setAttribute('aria-label', LINK[s.link] || '');
  const nav = (id, ic, name, n) => { const b = btn(tab === id ? 'on' : '', () => { if (tab === 'data') Data.leave(); if (id === 'data' && tab === 'data' && Data.back()) return; tab = id; draw(); if (id === 'data') Data.load(); }, icon(ic), name, n ? $('span', 'ph-badge num', String(n)) : null); if (tab === id) b.setAttribute('aria-current', 'page'); return b; };
  const deep = tab === 'data' && Data.inside(), out = deep && btn('ph-back', () => Data.back(), icon('back'));
  if (out) out.setAttribute('aria-label', '뒤로');
  root.replaceChildren($('header', 'ph-top', out, $('h1', 'ph-title', { ask: '승인', screen: 'PC 화면', data: Data.title(), set: '설정' }[tab]), link), body,
    $('nav', 'ph-tabs', nav('ask', 'check', '승인', (s.opens?.length || 0) + (s.hand ? 1 : 0)), nav('screen', 'screen', '화면', 0), nav('data', 'table', '결과', 0), nav('set', 'settings', '설정', 0)), ...(over ? [over] : []));
  body.scrollTop = top;
  const chips = body.querySelector('.chips');
  if (chips) chips.scrollLeft = side;
}

window.pcChanged = () => { draw(); if (tab === 'data') Data.load(); };
window.pcToast = (t) => { busy = ''; toast(t); draw(); };
window.pcAsk = () => { Data.leave(); tab = 'ask'; draw(); };
window.pcBack = () => { if (Hand.live()) return Hand.back(); if ( (tab === 'data' && Data.back())) return true; if (tab === 'ask') return false; tab = 'ask'; draw(); return true; };
setInterval(() => { for (const t of document.querySelectorAll('[data-until]')) { t.textContent = left(+t.dataset.until); if (+t.dataset.until <= Date.now()) draw(); } }, 1000);
draw();

'use strict';
// 폰 조작 앱의 화면. 틀과 색은 승인 앱의 것(app.css)을 쓴다
const ICON = {
  link: '<rect x="2" y="3" width="12" height="8" rx="1.2"/><path d="M6 13.5h4M8 11v2.5"/>',
  hand: '<rect x="4" y="1.800" width="8" height="12.400" rx="1.400"/><circle cx="8" cy="8" r="1.400"/>',
  lock: '<rect x="3.200" y="7" width="9.600" height="6.800" rx="1.200"/><path d="M5.300 7V5a2.700 2.700 0 0 1 5.400 0v2"/>',
  pause: '<path d="M5.800 3.500v9M10.200 3.500v9"/>',
  power: '<path d="M8 2.300v5.500"/><path d="M4.600 4.900a5 5 0 1 0 6.800 0"/>',
  info: '<circle cx="8" cy="8" r="6.200"/><path d="M8 7.200v4"/><circle cx="8" cy="5" r=".6" fill="currentColor"/>',
};
const LINK = { ok: '연결됨', new: '등록 전', ts: 'Tailscale 꺼짐', pc: 'PC에 못 닿음', net: '인터넷 없음', wait: '연결 중', off: '꺼짐' };
const $ = (tag, cls, ...kids) => { const e = document.createElement(tag); if (cls) e.className = cls; e.append(...kids.filter((k) => k || k === 0)); return e; };
const icon = (n) => { const t = document.createElement('template'); t.innerHTML = `<svg class="hqi" viewBox="0 0 16 16" aria-hidden="true">${ICON[n]}</svg>`; return t.content.firstChild; };
const btn = (text, fn) => { const b = $('button', 'btn', text); b.type = 'button'; b.onclick = fn; return b; };
const row = (ic, name, val, end, cls = '') => $('div', 'set', icon(ic), $('span', 'n', name), $('span', 'v num ' + cls, val), ...[end].flat());

const set = (text, paused = false, lent = false) => btn(text, () => { ctl.set(paused, lent); draw(); });

// 「다시」를 눌렀는데 바로 실패하면 화면이 그대로라 안 눌린 것 같다. 잠깐은 「연결 중」으로 둔다
let trying = 0;
const again = () => { trying = Date.now() + 700; ctl.retry(); draw(); setTimeout(draw, 750); };

function draw() {
  const s = JSON.parse(ctl.state()), root = document.getElementById('app');
  if (Date.now() < trying && s.link !== 'ok') s.link = 'wait';
  document.documentElement.dataset.theme = s.dark ? 'dark' : 'light';
  document.documentElement.style.setProperty('--fs-k', s.scale || 1);
  const held = s.paused ? '멈춤' : s.lent ? '폰 쓰는 중' : '';
  const good = s.link === 'ok' && !held, bad = ['ts', 'pc', 'net'].includes(s.link);
  const word = s.link === 'ok' && held ? held : s.link === 'off' && !s.on ? '' : LINK[s.link];
  root.replaceChildren(
    $('header', 'ph-top', $('h1', 'ph-title', '폰 조작'), $('span', 'link' + (bad ? ' bad' : ''), $('span', 'lamp ' + (good ? 'l-run' : bad ? 'l-bad' : 'l-idle')), good ? '' : word)),
    $('main', 'ph-body', $('section', '',
      s.link === 'new' ? row('link', '등록 번호', `${s.digits.slice(0, 4)} ${s.digits.slice(4)}`, null, 'code') : row('link', 'PC', s.link === 'off' ? '등록됨' : LINK[s.link], bad && btn('다시', again)),
      row('hand', '접근성', s.on ? '켜짐' : '꺼짐', !s.on && btn('켜기', () => ctl.access())),
      !s.on && row('lock', '막히면', '⋮ → 제한된 설정 허용', btn('앱 정보', () => ctl.info())),
      row('pause', 'PC의 조작', held || '허용', s.paused ? set('허용') : s.lent ? set('이어서') : [set('폰 쓰기', false, true), set('멈춤', true)]),
      row('power', '배터리 제한', s.battery ? '없음' : '있음', !s.battery && btn('풀기', () => ctl.battery())),
      row('info', '버전', s.version))));
}
window.draw = draw;
draw();
// 번호를 보여 주는 동안에는 PC에서 등록했는지 묻는다 (접근성이 켜져 있으면 앱이 스스로 묻는다)
setInterval(() => { const s = JSON.parse(ctl.state()); if (s.link === 'new' && !s.on) ctl.retry(); }, 3000);

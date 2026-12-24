'use strict';
// 모아 둔 결과: 표 목록 → 줄 목록 → 한 줄. 앱이 PC 의 표를 받아 준다 (sheets · sheet?id= · row?id=&gone=). 표의 글은 글로만 넣는다
const Data = (() => {
  let list = null, open = null, err = '', by = -1, down = true, undo = null, sheet = null, asked = 0;
  const URL_ = /^https?:\/\/\S+$/;

  async function get(u) {
    let r;
    try { r = await fetch(u, { cache: 'no-store' }); } catch { throw new Error('PC에 못 닿음'); }
    const v = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(v.text || 'PC에 못 닿음');
    return v;
  }
  async function load() {
    const id = open?.id || 0, mine = ++asked;
    let v = null, why = '';
    try { v = await get(id ? `sheet?id=${id}` : 'sheets'); } catch (e) { why = e.message; }
    if (mine !== asked) return; // 그사이 다른 곳을 열었다
    err = why;
    if (v) { if (id) open = v; else list = v.sheets; }
    if (tab === 'data') draw();
  }
  const go = (s) => { open = s; by = -1; down = true; undo = null; draw(); load(); };

  // ---- 값 ----
  const bare = (v) => v === null || v === undefined || v === '';
  /** 「12,900원」 · 「★ 4.8」 → 12900 · 4.8. 날짜처럼 숫자로 시작하기만 하는 글은 글로 본다 */
  function num(v) {
    if (typeof v === 'number') return v;
    const m = typeof v === 'string' && v.replace(/,/g, '').match(/^\D{0,3}?(-?\d+(?:\.\d+)?)\s?[^\d.:/-]{0,6}$/);
    return m ? +m[1] : null;
  }
  const site = (u) => { try { return new URL(u).hostname.replace(/^www\./, ''); } catch { return u; } };
  function show(v) {
    if (bare(v)) return '';
    if (typeof v === 'boolean') return v ? '예' : '아니요';
    // 연도에는 쉼표를 찍지 않는다
    if (typeof v === 'number') return Number.isInteger(v) && v >= 1900 && v <= 2100 ? String(v) : v.toLocaleString('ko');
    return URL_.test(v) ? site(v) : v;
  }
  function sorted() {
    if (by < 0) return down ? open.rows : [...open.rows].reverse();
    const k = down ? -1 : 1;
    return [...open.rows].sort((a, b) => {
      const x = a.v[by], y = b.v[by];
      if (bare(x) || bare(y)) return bare(x) - bare(y); // 빈 것은 늘 뒤에
      const m = num(x), n = num(y);
      return k * (m !== null && n !== null ? m - n : String(x).localeCompare(String(y), 'ko', { numeric: true }));
    });
  }

  // ---- 한 줄 ----
  function shut() { sheet?.remove(); sheet = null; }
  async function gone(row, on) {
    shut();
    try {
      await get(`row?id=${row.id}&gone=${on ? 1 : 0}`);
      undo = on ? row : null;
      await load();
    } catch (e) { toast(e.message); }
  }
  function detail(row) {
    const link = row.v.find((v) => URL_.test(v));
    const facts = $('ul', 'facts', ...open.cols.map((c, i) => !i || bare(row.v[i]) ? null : $('li', '', $('span', 'k', c), $('span', 'v num', show(row.v[i])))), $('li', '', $('span', 'k', '넣은 때'), $('span', 'v num', day(row.at))));
    const no = btn('big no', () => gone(row, true), '지우기'), to = link ? btn('big main', () => { shut(); pcApp.link(link); }, '열기') : btn('big', shut, '닫기');
    sheet = $('div', 'rv-dim', $('section', 'rv-sheet', $('h2', 'ask-w', show(row.v[0]) || '-'), facts, $('div', 'acts', no, to)));
    sheet.onclick = (e) => { if (e.target === sheet) shut(); };
    document.getElementById('app').append(sheet);
  }

  // ---- 화면 ----
  const none = (t) => $('section', 'card', $('div', 'none', $('span', 'lamp ' + (err ? 'l-bad' : 'l-idle')), t));
  function lists() {
    if (!list) return [none(err || '읽는 중')];
    if (!list.length) return [none('모은 것 없음')];
    return [$('section', '', ...list.map((s) => btn('set', () => go({ id: s.id, name: s.name }), icon('table'), $('span', 'n', s.name), $('span', 'v num', `${s.n}줄 · ${s.at ? day(s.at) : '-'}`), icon('right'))))];
  }
  function rows() {
    if (!open.rows) return [none(err || '읽는 중')];
    const out = [];
    if (undo) out.push($('section', 'card undo', $('div', 'warn', $('span', 's', '지움'), btn('btn', () => gone(undo, false), '되돌리기'))));
    if (!open.rows.length) return [...out, none('비어 있음')];
    const chip = (i, name) => btn('btn chip' + (by === i ? ' on' : ''), () => { if (by === i) down = !down; else { by = i; down = i < 0; } draw(); }, by === i ? `${name} ${down ? '↓' : '↑'}` : name);
    out.push($('div', 'chips', chip(-1, '최근'), ...open.cols.map((c, i) => chip(i, c))));
    out.push($('section', 'card', ...sorted().map((r) => btn('row cell', () => detail(r), $('span', 'n', show(r.v[0]) || '-'), $('span', 'e num', show(r.v[1])),
      $('span', 'p', r.v.slice(2).filter((v) => !bare(v)).map(show).join(' · ')), $('span', 'd num', day(r.at))))));
    return out;
  }

  return {
    load,
    page: () => (open ? rows() : lists()),
    title: () => open?.name || '결과',
    /** 스크롤 자리를 기억할 이름 */
    key: () => 'data' + (open?.id || ''),
    inside: () => !!open,
    /** 뒤로 단추: 떠 있는 것부터 닫는다 */
    back() { if (sheet) shut(); else if (open) { go(null); } else return false; return true; },
    leave() { shut(); undo = null; },
  };
})();

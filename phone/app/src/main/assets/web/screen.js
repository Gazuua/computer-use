'use strict';
// PC 창을 직접 보고 누르는 화면. 그림은 앱이 잠금을 풀어 준 것(frame?s=)을 받고, 입력은 pcApp.handSend 로만 나간다.
// 손짓: 누르기 = 클릭 · 밀기 = 굴리기 · 길게 누르고 끌기 = 마우스로 끌기 · 두 손가락 = 이 폰에서만 크게
const Hand = (() => {
  const HOLD = 380, SLOP = 9, NOTCH = 1.2; // 마우스 휠 120 이 화면 100 픽셀쯤이다
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  let root = null, on = false, turn = 0, seq = 0;
  let v = {}, area, cv, note, title, field, sheet, webOnly = [];
  let k = 1, base = 1, ox = 0, oy = 0, tall = 0, touchY = null; // 그림의 배율과 자리
  let keys = '', wide = false, picked = false; // picked: 고를 목록을 한 번 띄웠다 · keys: 'auto' = 글 칸을 눌러 떴다 · 'hand' = 내가 띄웠다

  // ---- 보내기 ----
  const asks = new Map();
  let last = 0;
  const send = (e) => { if (on) pcApp.handSend(JSON.stringify(e), 0); };
  const ask = (e) => new Promise((done) => {
    if (!on) return done({ ok: false, text: '' });
    const id = ++last;
    asks.set(id, done);
    setTimeout(() => { if (asks.delete(id)) done({ ok: false, text: '응답 없음' }); }, 20_000);
    pcApp.handSend(JSON.stringify(e), id);
  });
  const tell = async (e) => { const r = await ask(e); if (!r.ok && r.text) toast(r.text); return r; };
  window.pcReply = (id, a) => { const f = asks.get(id); asks.delete(id); if (f) f(a); };

  // ---- 그림 ----
  function place() {
    const w = cv.width * k, h = cv.height * k, aw = area.clientWidth, ah = area.clientHeight;
    ox = w <= aw ? (aw - w) / 2 : Math.min(0, Math.max(aw - w, ox));
    oy = h <= ah ? (keys ? 0 : (ah - h) / 2) : Math.min(0, Math.max(ah - h, oy));
    cv.style.transform = `translate(${ox}px, ${oy}px) scale(${k})`;
  }
  /** 폭과 (자판이 없을 때의) 높이에 맞춘다. 자판이 뜨면 줄이지 않고 누른 자리가 보이게 올린다 */
  function fit(reset) {
    if (!cv.width) return;
    if (!keys) tall = area.clientHeight;
    const old = base;
    base = Math.min(area.clientWidth / cv.width, Math.max(tall, area.clientHeight) / cv.height);
    k = reset ? base : Math.max(base, k * base / old);
    if (keys && touchY !== null) oy = area.clientHeight * 0.4 - touchY * k;
    place();
  }
  const spot = (p) => ({ x: (p.x - ox) / k, y: (p.y - oy) / k });
  const inside = (p) => p.x >= 0 && p.y >= 0 && p.x < cv.width && p.y < cv.height;

  async function show(h, jpg) {
    if (h.e) {
      note.textContent = h.e;
      if (h.pick && !picked) { picked = true; list(); }
      await wait(700);
      return;
    }
    note.textContent = '';
    if (!h.w) return;
    const bmp = jpg.byteLength ? await createImageBitmap(new Blob([jpg], { type: 'image/jpeg' })) : null;
    if (!root) return;
    const sized = cv.width !== h.w || cv.height !== h.h;
    if (sized) { cv.width = h.w; cv.height = h.h; }
    if (bmp) { cv.getContext('2d').drawImage(bmp, h.x, h.y); bmp.close(); }
    const f = v.f || 0;
    v = h;
    seq = h.s;
    title.textContent = h.t;
    for (const b of webOnly) b.disabled = !h.web;
    if (sized) fit(true);
    if (h.f !== f) h.f ? showKeys('auto') : keys === 'auto' && hideKeys();
  }

  async function pull() {
    const mine = ++turn;
    for (let bad = 0; on && turn === mine;) {
      if (document.hidden) { await wait(300); continue; }
      try {
        const r = await fetch('frame?s=' + seq, { cache: 'no-store' });
        if (r.status === 410) return; // 끝났다. 앱이 pcHand 로 닫는다
        if (!r.ok) throw 0;
        const b = await r.arrayBuffer(), n = new DataView(b).getUint16(0);
        if (!on || turn !== mine) return;
        bad = 0;
        await show(JSON.parse(new TextDecoder().decode(new Uint8Array(b, 2, n))), b.slice(2 + n));
      } catch {
        if (!root || turn !== mine) return;
        note.textContent = '다시 연결 중';
        seq = 0; // 놓친 그림이 있을 수 있다
        await wait(Math.min(3000, 400 * ++bad));
      }
    }
  }

  // ---- 손짓 ----
  const pts = new Map();
  let mode = '', from = null, timer = 0, pinch = null, roll = null, moved = null, fling = 0;
  const at = (e) => { const r = area.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top }; };
  const ring = (p, held) => { const d = $('i', 'rv-ring' + (held ? ' held' : '')); d.style.left = p.x + 'px'; d.style.top = p.y + 'px'; area.append(d); if (!held) setTimeout(() => d.remove(), 350); return d; };
  let held = null;

  /** 크게 본 그림을 먼저 밀고, 끝에 닿으면 PC 를 굴린다 */
  function drag(dx, dy) {
    const x = ox, y = oy;
    ox += dx; oy += dy;
    place();
    const rx = cv.width * k > area.clientWidth + 1 ? dx - (ox - x) : dx, ry = cv.height * k > area.clientHeight + 1 ? dy - (oy - y) : dy;
    roll.dx -= rx / k * NOTCH;
    roll.dy -= ry / k * NOTCH;
    if (!roll.timer) roll.timer = setTimeout(flush, 45, roll);
  }
  function flush(r) {
    r.timer = 0;
    const dx = Math.round(r.dx), dy = Math.round(r.dy);
    // 위아래로 밀 때 옆으로 새지 않게
    const side = Math.abs(dx) > Math.abs(dy) * 1.5;
    r.dx = r.dy = 0;
    if (dx || dy) send({ t: 'wheel', x: r.x, y: r.y, v: v.v, dx: side ? dx : 0, dy: side ? 0 : dy });
  }
  function glide(vx, vy) {
    let t = performance.now();
    const r = roll;
    const step = (n) => {
      const ms = Math.min(40, n - t);
      t = n;
      if (roll !== r || !root || Math.hypot(vx, vy) < 0.04) return;
      drag(vx * ms, vy * ms);
      vx *= 0.996 ** ms; vy *= 0.996 ** ms;
      fling = requestAnimationFrame(step);
    };
    fling = requestAnimationFrame(step);
  }
  function drop() {
    clearTimeout(timer);
    if (mode === 'drag') { if (moved) send(moved); send({ t: 'up' }); }
    moved = null;
    held?.remove();
    held = null;
  }

  function down(e) {
    if (!on || !cv.width) return;
    area.setPointerCapture(e.pointerId);
    cancelAnimationFrame(fling);
    const p = at(e);
    pts.set(e.pointerId, p);
    if (pts.size === 1) {
      mode = 'press';
      from = p;
      roll = null;
      timer = setTimeout(() => {
        const s = spot(from);
        if (mode !== 'press' || !inside(s)) return;
        mode = 'drag';
        pcApp.buzz();
        held = ring(from, true);
        send({ t: 'down', ...s, v: v.v });
      }, HOLD);
    } else if (pts.size === 2 && mode !== 'drag') {
      clearTimeout(timer);
      const [a, b] = [...pts.values()];
      mode = 'pinch';
      pinch = { d: Math.hypot(a.x - b.x, a.y - b.y) || 1, k, at: spot({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }) };
    }
  }
  function move(e) {
    const old = pts.get(e.pointerId);
    if (!old) return;
    const p = at(e);
    p.t = performance.now();
    pts.set(e.pointerId, p);
    if (mode === 'press' && Math.hypot(p.x - from.x, p.y - from.y) > SLOP) {
      clearTimeout(timer);
      const s = spot(from);
      mode = inside(s) ? 'scroll' : 'none';
      roll = { ...s, dx: 0, dy: 0, timer: 0, vx: 0, vy: 0 };
      old.x = from.x; old.y = from.y; old.t = p.t - 16;
    }
    if (mode === 'scroll') {
      const dx = p.x - old.x, dy = p.y - old.y, ms = Math.max(1, p.t - (old.t || p.t - 16));
      roll.vx = roll.vx * 0.6 + dx / ms * 0.4;
      roll.vy = roll.vy * 0.6 + dy / ms * 0.4;
      drag(dx, dy);
    } else if (mode === 'drag') {
      held.style.left = p.x + 'px'; held.style.top = p.y + 'px';
      if (!moved) requestAnimationFrame(() => { if (moved && mode === 'drag') { send(moved); moved = null; } });
      moved = { t: 'move', ...spot(p), v: v.v };
    } else if (mode === 'pinch' && pts.size === 2) {
      const [a, b] = [...pts.values()], c = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
      k = Math.min(base * 6, Math.max(base, pinch.k * Math.hypot(a.x - b.x, a.y - b.y) / pinch.d));
      ox = c.x - pinch.at.x * k;
      oy = c.y - pinch.at.y * k;
      place();
    }
  }
  function up(e) {
    const p = pts.get(e.pointerId);
    if (!pts.delete(e.pointerId)) return;
    if (mode === 'press' && e.type === 'pointerup') {
      const s = spot(from);
      if (inside(s)) { ring(from); touchY = s.y; tell({ t: 'tap', ...s, v: v.v }); }
    } else if (mode === 'scroll' && performance.now() - (p.t || 0) < 80) glide(roll.vx, roll.vy);
    drop();
    // 두 손가락을 하나씩 떼는 동안에는 아무것도 하지 않는다
    mode = pts.size ? 'none' : '';
  }

  // ---- 자판 ----
  function showKeys(how) {
    const secret = v.f === 2;
    if ((field.type === 'password') !== secret) { field.value = ''; field.type = secret ? 'password' : 'text'; }
    field.placeholder = secret ? '비밀번호' : '글';
    if (!keys) { keys = how; root.classList.add('typing'); }
    fit(false);
    if (how === 'hand' && !v.f) return; // 글 칸이 아니면 글쇠만. 폰 자판은 입력 칸을 누르면 뜬다
    field.focus();
    pcApp.keyboard(true);
  }
  function hideKeys() {
    if (!keys) return;
    keys = '';
    field.value = '';
    field.blur();
    pcApp.keyboard(false);
    root.classList.remove('typing');
    fit(false);
  }
  /** 쓴 글을 PC 의 칸에 넣는다. 비었으면 엔터 · 못 넣었으면 쓴 글을 돌려놓는다 */
  async function put() {
    const s = field.value, plain = field.type === 'text';
    field.value = '';
    field.focus();
    const r = await tell(s ? { t: 'text', s } : { t: 'key', k: 'enter' });
    if (s && !r.ok && plain && keys && field.type === 'text' && !field.value) field.value = s;
  }

  // ---- 화면 고르기 ----
  async function list() {
    if (sheet) return shut();
    const r = await tell({ t: 'list' });
    if (!r.ok || !root || sheet) return; // 기다리는 사이 또 눌렀으면 하나만
    const url = $('input', 'rv-in');
    url.type = 'url';
    url.placeholder = '주소';
    url.autocomplete = 'off';
    url.onkeydown = (e) => { if (e.key === 'Enter' && url.value.trim()) { tell({ t: 'open', url: url.value.trim() }); shut(); } };
    const rows = (r.value || []).map((x) => btn('rv-row' + (x.on ? ' on' : ''), () => { shut(); if (!x.on) tell({ t: 'go', to: x.id }); }, $('span', 'n', x.title || x.sub), $('span', 'p', x.sub)));
    sheet = $('div', 'rv-dim', $('section', 'rv-sheet', v.web ? url : null, ...rows));
    sheet.onclick = (e) => { if (e.target === sheet) shut(); };
    root.append(sheet);
  }
  function shut() { sheet?.remove(); sheet = null; }

  // ---- 열고 닫기 ----
  function build(what) {
    const tool = (ic, name, fn, web) => { const b = btn('', fn, icon(ic), name); if (web) { b.disabled = true; webOnly.push(b); } return b; };
    const key = (name, fn) => { const b = btn('btn', fn, name); b.onpointerdown = (e) => e.preventDefault(); return b; }; // 누르는 동안 자판이 내려가지 않게
    webOnly = [];
    const push = (name, k, label) => { const b = key(name, () => send({ t: 'key', k })); if (label) b.setAttribute('aria-label', label); return b; };
    v = {}; seq = 0; keys = ''; wide = picked = false; touchY = null; mode = ''; pts.clear();
    cv = $('canvas');
    cv.width = cv.height = 0;
    note = $('p', 'rv-note', '여는 중');
    title = $('span', 'rv-title', what || '');
    area = $('main', 'rv-area', cv, note);
    area.onpointerdown = down; area.onpointermove = move; area.onpointerup = area.onpointercancel = up;
    field = $('input', 'rv-in');
    field.type = 'text';
    field.autocomplete = 'off';
    field.spellcheck = false;
    field.setAttribute('autocapitalize', 'off');
    field.onkeydown = (e) => { if (e.key === 'Enter' && !e.isComposing) put(); };
    const x = btn('rv-x', () => pcApp.handEnd(false), icon('close'));
    x.setAttribute('aria-label', '그만두기');
    const w = tool('width', 'PC 폭', async () => { wide = !wide; w.classList.toggle('on', wide); const r = await tell({ t: 'wide', on: wide }); if (!r.ok) { wide = !wide; w.classList.toggle('on', wide); } }, true);
    root = $('div', 'rv',
      $('header', 'rv-top', x, title, btn('btn main', () => pcApp.handEnd(true), '완료')), area,
      $('div', 'rv-keys', $('div', 'rv-line', field, key('넣기', put)),
        $('div', 'rv-line rv-push', push('Esc', 'esc'), push('←', 'left', '왼쪽'), push('↑', 'up', '위'), push('↓', 'down', '아래'), push('→', 'right', '오른쪽')),
        $('div', 'rv-line rv-push', push('지움', 'backspace'), push('탭', 'tab'), push('엔터', 'enter'), push('전체 선택', 'ctrl+a'), key('닫기', hideKeys))),
      $('nav', 'rv-bar', tool('keyboard', '자판', () => showKeys('hand')), tool('back', '뒤로', () => tell({ t: 'nav', to: 'back' }), true),
        tool('reload', '새로 고침', () => tell({ t: 'nav', to: 'reload' }), true), w, tool('windows', '화면', list)));
    document.body.append(root);
  }
  function close() {
    drop();
    if (keys) pcApp.keyboard(false);
    shut();
    turn++;
    on = false;
    root?.remove();
    root = null;
    for (const f of asks.values()) f({ ok: false, text: '' });
    asks.clear();
  }

  window.addEventListener('resize', () => { if (root) fit(false); });
  window.pcHand = (up, why) => {
    if (!up) { close(); if (why) toast(why); draw(); return; }
    if (!root) build('');
    seq = 0;
    if (!on) { on = true; pull(); }
  };
  const open = (code, what) => {
    if (root) return;
    build(what);
    pcApp.handOpen(code, Math.round(area.clientWidth), Math.round(area.clientHeight));
  };
  window.pcHandOpen = (code) => { tab = 'screen'; draw(); open(code, ''); };

  return {
    open,
    live: () => !!root,
    /** 뒤로 단추: 떠 있는 것부터 닫는다 */
    back() { if (!root) return false; if (sheet) shut(); else if (keys) hideKeys(); else if (k > base * 1.01) fit(true); else return false; return true; },
  };
})();

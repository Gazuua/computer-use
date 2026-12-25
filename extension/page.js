// 페이지 안에서 읽고 누른다. 페이지의 스크립트와는 다른 자리(isolated world)에서 돈다.
(() => {
  if (globalThis.__pc) return;

  // ---- 요소 번호 ----

  const ids = new WeakMap(), els = new Map();
  let next = 1;
  /** 한 요소에서 글 묶음이 여럿 나올 수 있어 몇 번째인지(k)까지 본다 */
  function idOf(el, k = 0) {
    const a = ids.get(el) || [];
    if (!a.length) ids.set(el, a);
    if (!a[k]) { a[k] = next++; els.set(a[k], new WeakRef(el)); }
    return a[k];
  }
  function get(id) {
    const el = els.get(id)?.deref();
    if (!el?.isConnected) throw new Error('요소가 사라짐. look을 다시 하세요');
    return el;
  }

  // ---- 읽기 ----

  const SKIP = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'HEAD', 'IFRAME', 'FRAME', 'OBJECT', 'EMBED', 'CANVAS', 'VIDEO', 'AUDIO', 'MAP']);
  const ROLE = { button: 'button', link: 'link', checkbox: 'check', switch: 'check', menuitemcheckbox: 'check', radio: 'radio', menuitemradio: 'radio', tab: 'tab', menuitem: 'menu', option: 'item', combobox: 'combo', textbox: 'edit', searchbox: 'edit', slider: 'slider', spinbutton: 'spinner', treeitem: 'tree' };
  const INPUT = { checkbox: 'check', radio: 'radio', submit: 'button', button: 'button', reset: 'button', image: 'button', range: 'slider', file: 'file' };
  const tidy = (s) => s.replace(/[\s\u200b\ufeff]+/g, ' ').trim();
  const cut = (s, n) => (s.length > n ? s.slice(0, n) + '…' : s);
  const inline = (cs) => cs.display.startsWith('inline') || cs.display === 'contents';

  function children(n) {
    const root = n.shadowRoot || (n.localName.includes('-') && chrome.dom?.openOrClosedShadowRoot?.(n));
    if (root) return root.childNodes;
    if (n.localName === 'slot') { const a = n.assignedNodes({ flatten: true }); if (a.length) return a; }
    return n.childNodes;
  }

  /** 진짜 칸 없이 그림으로만 그린 라디오와 체크 상자 */
  function drawn(el) {
    if (el.textContent.trim()) return null;
    const c = [...el.classList].find((x) => /(radio|checkbox)([-_].*)?$/i.test(x));
    return c && { kind: /radio/i.test(c) ? 'radio' : 'check', on: /(radio|checkbox)[-_](.*[-_])?(checked|selected|on)$/i.test(c) };
  }

  function kindOf(el, cs, inPointer) {
    const t = el.localName, role = ROLE[(el.getAttribute('role') || '').trim().split(/\s+/)[0]];
    if (t === 'input') return el.type === 'hidden' ? null : INPUT[el.type] || 'edit';
    if (t === 'textarea') return 'edit';
    if (t === 'select') return 'combo';
    if (role) return role;
    if (t === 'button' || t === 'summary') return 'button';
    if (t === 'a' && el.hasAttribute('href')) return 'link';
    if (el.isContentEditable && !el.parentElement?.isContentEditable) return 'edit';
    if (el.hasAttribute('onclick')) return drawn(el)?.kind || 'button';
    // 손 모양 커서만 있는 단추. 안에 진짜 단추가 있으면 그쪽을 쓴다
    if (cs.cursor === 'pointer' && !inPointer && (t !== 'label' || !el.control && !el.htmlFor) && t !== 'body' && !el.querySelector('a[href],button,input,select,textarea,[role=button],[role=link]')) return drawn(el)?.kind || 'button';
    return null;
  }

  /** 눈에 보이는 글. 가격처럼 조각난 글은 붙이고 줄이 바뀌는 곳만 띄운다 */
  function textOf(el, hidden = false) {
    const parts = []; // 글은 문자열, 그림 이름은 { alt }
    const go = (n) => {
      if (n.nodeType === 3) { parts.push(n.data); return; }
      if (n.nodeType !== 1 || SKIP.has(n.tagName)) return;
      const cs = getComputedStyle(n);
      if (!hidden && (cs.display === 'none' || cs.visibility !== 'visible' || cs.opacity === '0')) return;
      if (n.localName === 'br') { parts.push(' '); return; }
      if (n.localName === 'img') { parts.push({ alt: tidy(n.alt || '') }); return; }
      if (n.localName === 'svg') { parts.push({ alt: tidy(n.getAttribute('aria-label') || n.querySelector('title')?.textContent || '') }); return; }
      // 별점처럼 글 없이 이름만 있는 것
      const label = n !== el && tidy(n.getAttribute('aria-label') || '');
      if (label && !n.textContent.trim() && !n.querySelector('img,svg')) {
        parts.push(/^[0-5](\.\d+)?$/.test(label) && /rating|star(?!t)/i.test(n.className + (n.firstElementChild?.className || '')) ? ` ★${label} ` : { alt: label });
        return;
      }
      // 별을 채운 너비로 그리는 별점
      const wide = /^([\d.]+)%$/.exec(n.style?.width || '');
      if (wide && !n.textContent.trim() && /rating|star(?!t)/i.test(`${n.className} ${n.parentElement?.className}`)) { parts.push(` ★${+(wide[1] / 20).toFixed(1)} `); return; }
      const gap = n !== el && !inline(cs);
      if (gap) parts.push(' ');
      for (const k of children(n)) go(k);
      if (gap) parts.push(' ');
    };
    go(el);
    const flat = (t) => t.replace(/\s+/g, ''), seen = flat(parts.filter((p) => typeof p === 'string').join(''));
    // 그림 이름이 옆의 글과 같으면 한 번만. 「삼성전자 로고」처럼 뒤에 붙은 말은 떼고 본다
    const bare = (t) => flat(t.replace(/\s*(로고|이미지|아이콘|사진|썸네일|logo|image|icon)$/i, ''));
    const s = tidy(parts.map((p) => (typeof p === 'string' ? p : !p.alt || seen.includes(flat(p.alt)) || bare(p.alt) && seen.includes(bare(p.alt)) ? ' ' : ` ${p.alt} `)).join(''));
    return s.length < 1000 ? s.replace(/(\S.{4,}?) \1(?= |$)/g, '$1') : s;
  }

  const byIds = (el, a) => tidy((el.getAttribute(a) || '').split(/\s+/).filter(Boolean).map((i) => el.getRootNode().getElementById?.(i)?.textContent || '').join(' '));

  /** 이 요소를 부르는 이름들. 첫째가 보여 줄 이름이고, 승인 판단은 전부 본다 */
  function names(el, kind) {
    const attr = (a) => tidy(el.getAttribute(a) || '');
    const button = el.localName === 'input' && INPUT[el.type] === 'button';
    let v;
    if (button) v = [tidy(el.value), attr('alt'), attr('aria-label'), attr('title'), el.type === 'submit' ? '제출' : ''];
    else if (['edit', 'combo', 'check', 'radio', 'slider', 'spinner', 'file'].includes(kind)) {
      const label = el.labels ? tidy([...el.labels].map((l) => textOf(l)).join(' ')) : '';
      const own = ['check', 'radio'].includes(kind) || kind === 'combo' && el.localName !== 'select' ? textOf(el) : '';
      v = [label, attr('aria-label'), byIds(el, 'aria-labelledby'), own, attr('placeholder'), attr('title'), attr('name')];
      if (!v.some(Boolean) && drawn(el)) v = [near(el)];
    } else {
      const t = textOf(el);
      v = [t, attr('aria-label'), byIds(el, 'aria-labelledby'), attr('title'), t ? '' : textOf(el, true)];
    }
    return [...new Set(v.filter(Boolean))].map((s) => cut(s, 200));
  }

  /** 사용자가 직접 넣어야 하는 칸 */
  function secret(el, list) {
    if (el.type === 'password') return true;
    if (/\b(cc-(number|csc|exp)|one-time-code|(current|new)-password)/.test(el.autocomplete || '')) return true;
    const key = [...list, el.name || '', el.id || ''].join(' ');
    return /카드\s*번호|주민\s*(등록)?\s*번호|여권\s*번호|외국인\s*등록|인증\s*번호|보안\s*카드|비밀\s*번호|password|passwd|\b(cvc|cvv|otp|pin)\b/i.test(key);
  }

  const valueOf = (el) => tidy(/^(slider|spinbutton)$/.test(el.getAttribute('role')) && !('value' in el) ? el.getAttribute('aria-valuetext') || el.getAttribute('aria-valuenow') || '' : el.localName === 'select' ? [...el.selectedOptions].map((o) => o.text).join(', ') : 'value' in el ? String(el.value ?? '') : el.innerText || '');
  function deepActive() {
    let a = document.activeElement;
    while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement;
    return a && a !== document.body && a !== document.documentElement && a.localName !== 'iframe' ? a : null;
  }

  /** 이름이 없는 칸 바로 옆의 글 */
  function near(el) {
    for (let n = el, up = 0; up < 4 && n.parentElement; n = n.parentElement, up++) {
      const t = textOf(n.nextElementSibling || n.parentElement) || textOf(n.parentElement);
      if (t) return cut(t, 40);
    }
    return '';
  }

  /** 페이지를 덮고 떠 있는 창. 이름표가 없으면 화면 가운데에 고정된 큰 상자로 알아본다 */
  function floating() {
    const seen = (e) => e.checkVisibility({ opacityProperty: true, visibilityProperty: true }) && e.getBoundingClientRect().width > 100;
    const named = [...document.querySelectorAll('dialog[open],[role=dialog],[role=alertdialog],[aria-modal=true]')].filter((e) => seen(e) && !e.parentElement?.closest('dialog,[role=dialog],[role=alertdialog],[aria-modal=true]'));
    if (named.length) return named;
    let box = null;
    for (let e = document.elementFromPoint(innerWidth / 2, innerHeight / 2); e && e !== document.body; e = e.parentElement) if (getComputedStyle(e).position === 'fixed') box = e;
    const r = box?.getBoundingClientRect();
    return r && r.width * r.height > innerWidth * innerHeight * 0.9 && box.innerText?.trim() ? [box] : [];
  }

  /** 이름이 없는 요소를 알아볼 실마리. 모양만 적은 클래스(Tailwind 등)는 뺀다 */
  function hint(el) {
    const all = [...el.classList].map((c) => c.replace(/^[!-]+/, '')), head = (c) => c.split('-')[0], many = (c) => all.filter((x) => head(x) === head(c)).length > 2;
    const words = all.filter((c) => !/[[\]:/]/.test(c) && !many(c)).slice(0, 3);
    const what = el.querySelector('svg') ? '아이콘' : el.querySelector('img') ? '그림' : '';
    const side = el.matches('input,select,textarea') ? near(el) : '';
    return tidy([el.id, ...words, what, side && `${side} 옆`].join(' ')) || '모양만 있음';
  }

  /** 모양으로만 골라졌다고 알리는 단추 (class="selected" 등) */
  function lit(el, kind) {
    if (!['button', 'link', 'tab', 'menu', 'item'].includes(kind)) return false;
    const says = (n) => [...n.classList].some((c) => /^(is-|_)?(selected|active|checked|on)$|(^|_)(selected|active|checked)(__|$)/i.test(c));
    return says(el) || el.parentElement?.localName === 'li' && says(el.parentElement);
  }

  function item(el, kind, all) {
    const list = names(el, kind), field = ['edit', 'combo', 'slider', 'spinner'].includes(kind);
    const name = list[0] || '', hide = field && kind !== 'combo' && secret(el, list);
    const on = (a) => el.getAttribute(a) === 'true';
    let l = kind + (name ? ` "${name}"` : '');
    if (!name) {
      const to = kind === 'link' && /^https?:/.test(el.href) ? new URL(el.href).pathname : '';
      l += ` [이름 없음: ${cut(to.length > 1 ? to : hint(el), 40)}]`;
    }
    if (hide) l += ' [직접 입력]';
    const v = field && !hide ? cut(valueOf(el), 120) : '';
    if (v && v !== name) l += ` = "${v}"`;
    if (['check', 'radio'].includes(kind) && drawn(el)?.on || (el.control || el).checked && ['check', 'radio'].includes(kind) || on('aria-checked') || on('aria-pressed')) l += ' [켜짐]';
    else if (on('aria-selected') || lit(el, kind) || el.hasAttribute('aria-current') && !on('aria-hidden') && el.getAttribute('aria-current') !== 'false') l += ' [선택]';
    if (on('aria-expanded') || el.localName === 'summary' && el.parentElement?.open) l += ' [펼침]';
    if (el === deepActive()) l += ' [포커스]';
    if (el.disabled || on('aria-disabled')) l += ' [비활성]';
    if (all && el.localName === 'select') l += ` {${[...el.options].slice(0, 40).map((o) => tidy(o.text)).join(' | ')}}`;
    return { l, n: name, v, s: hide };
  }

  /** 모양을 바꾸려고 숨기거나 화면 밖으로 치운 칸은 이름표가 그 자리를 대신한다 */
  function boxOf(el) {
    if (!el.labels?.length || !['checkbox', 'radio', 'file'].includes(el.type)) return el;
    const r = el.getBoundingClientRect(), away = r.width < 2 || r.height < 2 || r.right + scrollX <= 0 || r.bottom + scrollY <= 0;
    if (!away && el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return el;
    return [...el.labels].find((l) => l.checkVisibility({ opacityProperty: true, visibilityProperty: true }) && l.getClientRects().length) || el;
  }

  function read(all) {
    const W = innerWidth, H = innerHeight, out = [];
    if (W < 2 || H < 2 || !document.body) return null;
    let buf = '', from = null;
    const nth = new Map(), pop = new Set(floating());
    let outer = null; // 바로 바깥에서 적은 요소. 링크 안에 같은 이름의 링크가 또 있으면 한 번만 적는다
    let clip = null; // 접어 둔 목록처럼 바깥 상자가 잘라서 안 보이는 것을 가린다
    const put = (el, o, box) => {
      const r = box.getBoundingClientRect();
      if (!all && (r.width < 2 || r.height < 2 || r.right <= 0 || r.left >= W)) return;
      if (!all && clip && (r.bottom <= clip.top + 1 || r.top >= clip.bottom - 1 || r.right <= clip.left + 1 || r.left >= clip.right - 1)) return;
      out.push({ ...o, p: r.bottom <= 0 ? -1 : r.top >= H ? 1 : 0 });
    };
    const flush = () => {
      const t = tidy(buf), el = from;
      buf = ''; from = null;
      if (!t || !el) return;
      const k = (nth.get(el) || 0) + 1;
      nth.set(el, k);
      const kind = el.closest('h1,h2,h3,h4,h5,h6,[role=heading]') ? 'title' : 'text', s = cut(t, all ? 2000 : 300);
      put(el, { i: idOf(el, k), l: `${kind} "${s}"`, n: s, v: '', s: false }, el);
    };
    const visit = (n, quiet, ghost, inPointer) => {
      const was = [clip, outer];
      walk(n, quiet, ghost, inPointer);
      [clip, outer] = was;
    };
    const walk = (n, quiet, ghost, inPointer) => {
      if (n.nodeType === 3) {
        if (quiet || ghost) return;
        if (n.data.trim()) from ??= n.parentElement;
        buf += n.data;
        return;
      }
      if (n.nodeType !== 1 || SKIP.has(n.tagName)) return;
      const cs = getComputedStyle(n);
      if (cs.display === 'none') return;
      if (n.localName === 'br') { buf += ' '; return; }
      if (cs.position === 'fixed' || (cs.position === 'absolute' && clip?.loose)) clip = null;
      const kind = kindOf(n, cs, inPointer), unseen = cs.visibility !== 'visible', faint = ghost || cs.opacity === '0';
      const block = !inline(cs);
      if (block || kind) flush();
      let hush = quiet;
      if (pop.has(n)) { const h = n.querySelector('h1,h2,h3,h4'), t = tidy(n.getAttribute('aria-label') || '') || byIds(n, 'aria-labelledby') || (h && textOf(h)) || cut(textOf(n), 40); put(n, { i: idOf(n), l: `dialog "${t}" [위에 뜬 창]`, n: t, v: '', s: false }, n); }
      if (kind) {
        const box = boxOf(n);
        if (all || box !== n || (!unseen && !faint)) {
          const it = item(n, kind, all), had = out.length;
          if (!it.n || outer?.kind !== kind || outer.n !== it.n) put(n, { i: idOf(n), ...it }, box);
          if (out.length > had) outer = { kind, n: it.n };
        }
        if (['edit', 'combo'].includes(kind)) return;
        hush = true;
      } else if (n.localName === 'label' && ['checkbox', 'radio'].includes(n.control?.type) && !n.control.checkVisibility() && !unseen && !faint) {
        // 진짜 칸은 없애고 이름표만 보여 주는 체크 상자
        put(n, { i: idOf(n), ...item(n, INPUT[n.control.type], all) }, n);
        hush = true;
      } else if (n.localName === 'label' && n.control && !n.querySelector('a[href],button')) {
        hush = true; // 글은 그 칸의 이름으로 나온다
      } else if (all && n.localName === 'img' && n.alt && !quiet) {
        put(n, { i: idOf(n), l: `image "${cut(tidy(n.alt), 200)}"`, n: tidy(n.alt), v: '', s: false }, n);
      }
      if (/hidden|clip/.test(cs.overflowX + cs.overflowY) && n !== document.body) {
        const r = n.getBoundingClientRect(), o = clip || { left: -1e9, top: -1e9, right: 1e9, bottom: 1e9 };
        const x = /hidden|clip/.test(cs.overflowX), y = /hidden|clip/.test(cs.overflowY);
        clip = { left: x ? Math.max(o.left, r.left) : o.left, right: x ? Math.min(o.right, r.right) : o.right, top: y ? Math.max(o.top, r.top) : o.top, bottom: y ? Math.min(o.bottom, r.bottom) : o.bottom, loose: cs.position === 'static' };
      }
      for (const c of children(n)) visit(c, hush, faint || (c.nodeType === 3 && unseen), inPointer || cs.cursor === 'pointer');
      if (block || kind) flush();
    };
    visit(document.body, false, false, false);
    flush();
    return { url: location.href, items: out.slice(0, 5000) };
  }

  // ---- 하기 ----

  const shut = (el) => el.disabled || el.getAttribute('aria-disabled') === 'true';
  const inView = (x, y) => x >= 0 && y >= 0 && x < innerWidth && y < innerHeight;
  // 뒤에 있는 탭에서는 그리지 않고 타이머도 1초씩 늦춰지므로 기다리지 않는다
  const nextFrame = () => document.hidden || new Promise((r) => { const t = setTimeout(r, 60); requestAnimationFrame(() => { clearTimeout(t); r(); }); });

  function middle(el) {
    const r = [...boxOf(el).getClientRects()].find((q) => q.width > 1 && q.height > 1);
    return r ? [r.left + r.width / 2, r.top + r.height / 2] : null;
  }
  function hitAt(x, y) {
    let n = document.elementFromPoint(x, y);
    for (let i; n?.shadowRoot && (i = n.shadowRoot.elementFromPoint(x, y)) && i !== n;) n = i;
    return n;
  }
  const holds = (a, b) => { for (let n = b; n; n = n.parentNode || n.host) if (n === a) return true; return false; };

  async function bring(el) {
    let m = middle(el);
    if (m && inView(...m)) return m;
    boxOf(el).scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
    await nextFrame();
    m = middle(el);
    if (!m) throw new Error('화면에 보이지 않는 요소');
    return m;
  }

  /** 그 자리에 정말 그 요소가 있는지. 팝업이 덮고 있으면 누르지 않는다 */
  function clear(el, [x, y]) {
    const hit = hitAt(x, y);
    if (!hit || holds(el, hit) || holds(hit, el)) return hit && holds(el, hit) ? hit : el;
    // 이름표를 눌러야 알아듣는 페이지가 있다 (쿠팡의 정렬)
    if ([...(el.labels || [])].some((l) => holds(l, hit))) return hit;
    const near = 'a,button,label,[role=button],[role=link]';
    if (el.closest(near) && el.closest(near) === hit.closest(near)) return el;
    let top = hit;
    for (let n = hit; n && !holds(n, el); n = n.parentElement) top = n;
    throw new Error(`다른 요소에 가려짐: "${cut(textOf(hit) || textOf(top) || hit.localName, 60)}"`);
  }

  function fire(el, type, [x, y], more = {}) {
    const C = type.startsWith('pointer') ? PointerEvent : MouseEvent, quietly = /enter$|leave$/.test(type);
    return el.dispatchEvent(new C(type, { bubbles: !quietly, cancelable: !quietly, composed: true, view: window, clientX: x, clientY: y, screenX: x + screenX, screenY: y + screenY, button: 0, pointerId: 1, pointerType: 'mouse', isPrimary: true, ...more }));
  }
  const over = (el, m) => ['pointerover', 'pointerenter', 'mouseover', 'mouseenter', 'pointermove', 'mousemove'].forEach((t) => fire(el, t, m));

  /** alert가 떠도 여기서 답이 막히지 않게 다음 차례에 한다 (뒤에 있는 탭에서도 늦춰지지 않는 방법) */
  const later = (f) => { const c = new MessageChannel(); c.port1.onmessage = () => { c.port1.close(); f(); }; c.port2.postMessage(0); };

  function press(el, m, times) {
    over(el, m);
    for (let i = 1; i <= times; i++) {
      let t = el.isConnected ? el : hitAt(...m) || el;
      const go = fire(t, 'pointerdown', m, { buttons: 1, detail: i });
      if (go && fire(t, 'mousedown', m, { buttons: 1, detail: i })) t.closest('a[href],button,input,select,textarea,summary,[tabindex],[contenteditable]')?.focus({ preventScroll: true });
      if (!t.isConnected) t = hitAt(...m) || t;
      fire(t, 'pointerup', m, { detail: i });
      if (go) fire(t, 'mouseup', m, { detail: i });
      follow(t, () => fire(t, 'click', m, { detail: i }));
    }
    if (times === 2) fire(el, 'dblclick', m, { detail: 2 });
  }

  /** 새 탭으로 열리는 링크. 사람이 누른 것이 아니면 크롬이 팝업으로 보고 막으므로 확장이 연다 */
  function follow(t, tap) {
    const a = t.closest('a[href]'), bare = (u) => u.split('#')[0];
    if (!a?.target || /^_(self|parent|top)$/i.test(a.target) || !/^https?:/.test(a.href) || bare(a.href) === bare(location.href)) return tap();
    const url = a.href;
    let own = true; // 페이지가 스스로 처리하는 링크. 창을 열려다 막혔을 수 있다 (쿠팡의 상품)
    const last = (e) => { if (!e.defaultPrevented) { own = false; e.preventDefault(); } };
    addEventListener('click', last);
    tap();
    removeEventListener('click', last);
    chrome.runtime.sendMessage({ open: url, own });
  }

  /** 무엇을 누르게 되는지. 엔진이 이것을 보고 승인이 필요한지 정한다 */
  async function probe(id) {
    const el = get(id);
    let hit = null;
    // 가려졌으면 누를 때 알게 된다
    try { hit = await reach(el, await bring(el), 1); } catch { /* 화면에 없는 요소 */ }
    return told(el, hit);
  }

  /** 잠깐 덮는 것이 있으면 조금 기다린다 */
  async function reach(el, m, tries = 6) {
    for (let i = 1; ; i++) {
      try { return clear(el, m); } catch (e) { if (i >= tries) throw e; await new Promise((r) => setTimeout(r, 100)); }
    }
  }

  /** `hit`은 그 자리에서 실제로 눌리는 것. 큰 카드를 가리켰는데 그 안의 단추가 눌릴 수 있다 */
  function told(el, hit) {
    const outer = 'a[href],button,summary,label,[role=button],[role=link],[role=menuitem],[role=tab],[onclick]';
    // 글을 가리켰으면 그것을 품은 단추가 눌린다
    const act = el.closest(outer), under = hit?.closest(outer);
    const kind = kindOf(el, getComputedStyle(el), false) || 'text', list = names(el, kind);
    if (act && act !== el) list.push(...names(act, 'button'));
    if (under && under !== act && under !== el) list.push(...names(under, 'button'));
    if (act?.localName === 'label' && act.control) el = act.control;
    // 다른 페이지로 넘어가기만 하는 링크인지
    const a = (hit || el).closest('a[href]'), inner = under && a && under !== a && holds(a, under) && under.matches('button,[role=button],[onclick]'), link = !!a && !inner && /^https?:/.test(a.href) && a.href.split('#')[0] !== location.href.split('#')[0] && !a.hasAttribute('onclick') && a.getAttribute('role') !== 'button';
    // 장바구니에서는 주문서로 넘어갈 뿐이다
    const last = location.pathname.split('/').pop(), cart = (/^cart\./i.test(location.host) || /(cart|basket)(?![a-z])/i.test(last)) && !/checkout|payment|order/i.test(last);
    return { names: [...new Set(list)], secret: ['edit', 'spinner'].includes(kind) && secret(el, list), kind, to: cart ? 'cart' : link ? 'link' : '' };
  }

  async function click(id, seen, times = 1) {
    const el = get(id), m = await bring(el);
    // 앞의 일이 끝나는 동안만 잠기는 단추가 많다
    for (const t = Date.now(); shut(el) && Date.now() - t < 1500;) await new Promise((r) => setTimeout(r, 100));
    if (shut(el)) throw new Error('비활성 상태라 누를 수 없음');
    const t = await reach(el, m);
    // 승인 판단에 쓴 이름이 그사이 바뀌었으면 누르지 않는다
    if (JSON.stringify(told(el, t).names) !== JSON.stringify(seen)) throw new Error('누르기 직전에 이름이 바뀜. look을 다시 하세요');
    later(() => { expect(t); press(t, m, times); });
    return seen[0] || '';
  }

  const typable = (el) => el.isContentEditable || el.localName === 'textarea' || (el.localName === 'input' && !INPUT[el.type]);
  function ready(el) {
    if (shut(el)) throw new Error('비활성 상태라 넣을 수 없음');
    if (el.readOnly) throw new Error('읽기 전용 칸');
    if (typable(el) && secret(el, names(el, 'edit'))) throw new Error('비밀번호 · 카드번호 같은 칸은 사용자가 직접 입력해야 함');
  }
  const changed = (el, data) => { el.dispatchEvent(new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertText', data })); el.dispatchEvent(new Event('change', { bubbles: true })); };
  function fill(el, text) {
    const P = el.localName === 'textarea' ? HTMLTextAreaElement : el.localName === 'select' ? HTMLSelectElement : HTMLInputElement;
    Object.getOwnPropertyDescriptor(P.prototype, 'value').set.call(el, text);
  }

  async function set(id, text) {
    const el = get(id);
    ready(el);
    await bring(el);
    if (el.localName === 'select') {
      const o = [...el.options], q = tidy(text).toLowerCase(), t = (x) => tidy(x.text).toLowerCase();
      const hit = o.find((x) => t(x) === q) || o.find((x) => x.value === text) || o.find((x) => t(x).includes(q));
      if (!hit) throw new Error(`그런 선택지가 없음. 있는 것: ${cut(o.map((x) => tidy(x.text)).join(' | '), 300)}`);
      fill(el, hit.value);
      changed(el, null);
      return tidy(hit.text);
    }
    if (el.type === 'checkbox' || el.type === 'radio') throw new Error('켜고 끄는 칸은 click으로 누르세요');
    if (el.type === 'range' || el.getAttribute('role') === 'slider') return slide(el, text);
    if (!typable(el)) throw new Error('글을 넣는 칸이 아님');
    el.focus({ preventScroll: true });
    if (el.isContentEditable) { getSelection().selectAllChildren(el); document.execCommand('insertText', false, text); } else { fill(el, text); changed(el, text); }
    return valueOf(el);
  }

  /** 슬라이더를 그 값의 자리로 옮긴다. 1:30처럼 적으면 초로 센다 */
  function slide(el, text) {
    const v = /^\d+(:\d+)+$/.test(text.trim()) ? text.split(':').reduce((a, x) => a * 60 + +x, 0) : parseFloat(text);
    if (!Number.isFinite(v)) throw new Error('슬라이더에는 숫자를 넣으세요');
    if (el.type === 'range') { fill(el, String(v)); changed(el, null); return valueOf(el); }
    const num = (a, d) => { const x = parseFloat(el.getAttribute(a)); return Number.isFinite(x) ? x : d; };
    const lo = num('aria-valuemin', 0), hi = num('aria-valuemax', 100), r = el.getBoundingClientRect(), k = Math.min(1, Math.max(0, (v - lo) / (hi - lo || 1)));
    const m = el.getAttribute('aria-orientation') === 'vertical' ? [r.left + r.width / 2, r.bottom - r.height * k] : [r.left + r.width * k, r.top + r.height / 2];
    press(clear(el, [Math.min(m[0], r.right - 1), m[1]]), m, 1);
    return valueOf(el);
  }

  async function type(id, text) {
    const el = id ? get(id) : deepActive();
    if (!el || !typable(el)) throw new Error('글을 넣을 칸이 없음. into에 번호를 적으세요');
    ready(el);
    if (id) await bring(el);
    if (el !== deepActive()) {
      el.focus({ preventScroll: true });
      if (el.isContentEditable) { const s = getSelection(); s.selectAllChildren(el); s.collapseToEnd(); } else try { el.setSelectionRange(el.value.length, el.value.length); } catch { /* 숫자 · 메일 칸 */ }
    }
    const before = valueOf(el);
    if (!document.execCommand('insertText', false, text) || (valueOf(el) === before && tidy(text))) {
      if (el.isContentEditable) throw new Error('이 칸에는 넣지 못함');
      fill(el, el.value + text);
      changed(el, text);
    }
    return valueOf(el);
  }

  const focusables = () => [...document.querySelectorAll('a[href],button,input:not([type=hidden]),select,textarea,summary,[tabindex],[contenteditable]')].filter((e) => e.tabIndex >= 0 && !e.disabled && e.checkVisibility());
  const KEY = { enter: ['Enter', 13], tab: ['Tab', 9], esc: ['Escape', 27], escape: ['Escape', 27], space: [' ', 32], backspace: ['Backspace', 8], delete: ['Delete', 46], up: ['ArrowUp', 38], down: ['ArrowDown', 40], left: ['ArrowLeft', 37], right: ['ArrowRight', 39], home: ['Home', 36], end: ['End', 35], pageup: ['PageUp', 33], pagedown: ['PageDown', 34] };
  const submitter = (el) => el.form && [...el.form.elements].find((b) => (b.type === 'submit' || b.type === 'image') && !b.disabled);

  /** 지금 포커스가 있는 칸, 그리고 거기서 Enter를 치면 눌리는 것의 이름 */
  function active() {
    const el = deepActive();
    if (!el) return null;
    const kind = kindOf(el, getComputedStyle(el), false) || 'text', list = names(el, kind);
    const b = el.localName === 'input' && submitter(el);
    return { i: idOf(el), secret: typable(el) && secret(el, list), names: b ? names(b, 'button') : kind === 'edit' ? [] : list };
  }

  function key(combo) {
    const parts = combo.toLowerCase().split('+').map((s) => s.trim()), name = parts.pop();
    const [k, code] = KEY[name] || (name.length === 1 ? [name, name.toUpperCase().charCodeAt(0)] : []);
    if (!k) throw new Error('페이지 안에서 못 치는 키. "mouse":true를 붙이면 진짜 키로 침');
    const mod = { ctrlKey: parts.includes('ctrl'), shiftKey: parts.includes('shift'), altKey: parts.includes('alt'), metaKey: parts.includes('win') };
    const el = deepActive() || document.body;
    if (typable(el)) ready(el);
    const send = (type) => el.dispatchEvent(new KeyboardEvent(type, { key: k, code: k.length === 1 && /[a-z]/.test(k) ? `Key${k.toUpperCase()}` : k === ' ' ? 'Space' : k, keyCode: code, which: code, bubbles: true, cancelable: true, composed: true, view: window, ...mod }));
    later(() => {
      let go = send('keydown');
      if (go && (k === 'Enter' || k.length === 1) && !mod.ctrlKey) go = send('keypress');
      if (go) after(el, k, mod);
      send('keyup');
    });
    return combo;
  }
  /** 브라우저가 그 키에 원래 하는 일 */
  function after(el, k, mod) {
    const text = typable(el), tap = () => press(el, middle(el) || [0, 0], 1);
    if (mod.ctrlKey) { if (k === 'a') document.execCommand('selectAll'); else if (k === 'z') document.execCommand('undo'); return; }
    if (k === 'Enter') {
      if (el.localName === 'input' && el.form) { const b = submitter(el); if (b) b.click(); else el.form.requestSubmit(); } else if (text && el.localName !== 'input') document.execCommand('insertLineBreak'); else if (el.closest('a[href],button,summary,[role=button]')) tap();
    } else if (k === ' ' && !text) { if (el.closest('button,summary,input,[role=button],[role=checkbox]')) tap(); else scrollBy(0, innerHeight * 0.9); } else if (k === 'Tab') {
      const f = focusables(), i = f.indexOf(el);
      f[(i + (mod.shiftKey ? -1 : 1) + f.length) % f.length]?.focus();
    } else if (k === 'Backspace') document.execCommand('delete');
    else if (k === 'Delete') document.execCommand('forwardDelete');
    else if (text) { if (k.length === 1) document.execCommand('insertText', false, mod.shiftKey ? k.toUpperCase() : k); } else {
      const y = { PageDown: innerHeight * 0.9, PageUp: -innerHeight * 0.9, ArrowDown: 80, ArrowUp: -80, End: 1e7, Home: -1e7 }[k];
      if (y) scrollBy(0, y);
    }
  }

  async function hover(id) {
    const el = get(id), m = await bring(el);
    later(() => over(clear(el, m), m));
    return names(el, 'button')[0] || '';
  }

  async function scroll(id, amount) {
    let box = id ? get(id) : null;
    for (; box && box !== document.body; box = box.parentElement) {
      if (box.scrollHeight > box.clientHeight + 4 && /auto|scroll|overlay/.test(getComputedStyle(box).overflowY)) break;
    }
    if (!box || box === document.body) box = document.scrollingElement || document.documentElement;
    box.scrollBy({ top: amount * 100, behavior: 'instant' });
    await nextFrame();
    return `${Math.round(box.scrollTop)} / ${Math.round(box.scrollHeight - box.clientHeight)}px`;
  }

  /** 사진 좌표의 자리에 있는 것 */
  function at(x, y) {
    const el = hitAt(x, y);
    if (!el) throw new Error('화면 밖의 좌표');
    if (el.localName === 'iframe') throw new Error('그 자리는 페이지 속 다른 페이지. 번호로 누르거나 "mouse":true를 붙이세요');
    return idOf(el.closest('a[href],button,input,select,textarea,summary,label,[role=button],[role=link],[onclick]') || el);
  }

  /** 요소의 HTML과 모양. 사이트에 맞춰 고칠 때 본다. 칸에 든 값은 뺀다 */
  function html(id, up = 0) {
    let el = get(id);
    while (up-- > 0 && el.parentElement) el = el.parentElement;
    const c = el.cloneNode(true), r = el.getBoundingClientRect(), cs = getComputedStyle(el);
    for (const n of [c, ...c.querySelectorAll('[value]')]) n.removeAttribute('value');
    for (const n of c.querySelectorAll('*')) for (const k of ['srcset', 'sizes', 'd', 'src']) n.removeAttribute(k);
    const box = [r.left, r.top, r.width, r.height].map(Math.round).join(' ');
    return `자리 ${box} / display ${cs.display}, position ${cs.position}, overflow ${cs.overflow}, visibility ${cs.visibility}, opacity ${cs.opacity}\n${cut(c.outerHTML, 6000)}`;
  }

  /** 보이는 상태가 되고 한 번 그려질 때까지. 그 전에는 진짜 클릭이 버려진다 */
  async function awake(ms) {
    for (const t = Date.now(); document.hidden && Date.now() - t < ms;) await new Promise((r) => setTimeout(r, 20));
    if (document.hidden) return false;
    await nextFrame();
    return true;
  }

  const view = () => ({ w: innerWidth, h: innerHeight, dpr: devicePixelRatio });

  /** 진짜 마우스로 누를 자리. 맨 바깥 페이지 기준 */
  async function place(id) {
    const el = get(id);
    for (let again = false; ; again = true) {
      let [x, y] = await bring(el), w = window;
      while (w !== w.parent) {
        let f = null;
        try { f = w.frameElement; } catch { /* 다른 사이트 */ }
        if (!f) throw new Error('다른 사이트가 넣은 틀 안이라 자리를 알 수 없음');
        const r = f.getBoundingClientRect();
        x += r.left + f.clientLeft;
        y += r.top + f.clientTop;
        w = w.parent;
      }
      // 틀 안에서는 보여도 틀이 화면 밖일 수 있다
      if (x >= 0 && y >= 0 && x < w.innerWidth && y < w.innerHeight) return { x, y, w: w.innerWidth, h: w.innerHeight, dpr: devicePixelRatio };
      if (again) throw new Error('화면에 들어오지 않는 요소');
      el.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
      await nextFrame();
    }
  }

  const go = (n) => { later(() => history.go(n)); };

  let moves = 0, movedAt = 0, fresh = false, until = 0;
  const restless = new WeakMap(); // 누르지 않아도 움직이던 곳과 그때 (시계, 넘어가는 광고)
  const says = (n) => n.nodeType === 3 ? !!n.data.trim() : n.nodeType === 1 && !/^(SCRIPT|STYLE|LINK|TEMPLATE)$/.test(n.nodeName) && !!n.textContent.trim();
  /** 이제 누른다. 새 글이 오는지 본다. 새 탭으로 가는 링크는 탭이 늦게 생길 수 있어 보지 않는다 */
  const expect = (el) => { fresh = false; until = el.closest('a[target]:not([target=_self])') ? 0 : performance.now() + 6000; };
  new MutationObserver((m) => {
    const now = performance.now();
    moves += m.length;
    movedAt = now;
    if (now > until) { for (const r of m) restless.set(r.target, now); return; }
    fresh ||= m.some((r) => !(restless.get(r.target) > until - 16_000) && (r.type === 'characterData' ? says(r.target) : [...r.addedNodes].some(says)));
  }).observe(document, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ['class', 'style', 'hidden', 'disabled', 'aria-expanded'] });
  const SEL = 'table,[role=table],[role=grid],[role=treegrid]', shown = (e) => e.checkVisibility({ visibilityProperty: true });
  /** 바로 앞에 있는 제목 */
  const head = (t) => {
    for (let n = t, up = 0; n && up < 4; n = n.parentElement, up++) for (let p = n.previousElementSibling, i = 0; p && i < 4; p = p.previousElementSibling, i++) {
      const h = p.matches('h1,h2,h3,h4,h5,h6,[role=heading]') ? p : [...p.querySelectorAll('h1,h2,h3,h4,h5,h6,[role=heading]')].at(-1);
      if (h && shown(h)) return textOf(h);
    }
    return '';
  };

  /** 상품처럼 같은 모양이 되풀이되는 목록을 「글, 주소」 두 칸으로. 메뉴처럼 글이 짧은 것은 뺀다 */
  function cards() {
    const alike = new Map(), lists = new Map(); // 바깥 요소 → 모양이 같은 칸 수, 목록 → 칸 → 첫 링크
    const many = (n) => {
      const p = n.parentElement;
      if (!alike.has(p)) { const c = {}; for (const k of p.children) if (k.matches('a[href]') || k.querySelector('a[href]')) c[k.localName] = (c[k.localName] || 0) + 1; alike.set(p, c); }
      return alike.get(p)[n.localName];
    };
    for (const a of document.querySelectorAll('a[href]')) {
      if (!/^https?:/.test(a.href) || !shown(a) || a.closest(SEL)) continue;
      let n = a;
      while (n.parentElement && n.parentElement !== document.body && many(n) < 4) n = n.parentElement;
      if (!n.parentElement || many(n) < 4) continue;
      const box = lists.get(n.parentElement) || new Map();
      lists.set(n.parentElement, box);
      if (!box.has(n)) box.set(n, a);
    }
    const list = [];
    for (const [box, items] of lists) {
      const rows = [...items].slice(0, 2000).map(([n, a]) => [cut(textOf(n), 500), a.href]).filter((r) => r[0]);
      const long = rows.map((r) => r[0].length).sort((x, y) => x - y);
      if (rows.length < 4 || long[long.length >> 1] < 20) continue;
      list.push({ title: cut(head(box), 80), list: true, rows: [['글', '주소'], ...rows] });
    }
    return list;
  }

  /** 표를 칸 그대로. 합친 칸은 걸친 자리마다 채우고, 자리만 잡는 표(배치용)는 뺀다. 목록은 뒤에 붙인다 */
  function tables() {
    const say = (c) => {
      const t = textOf(c), f = t ? null : c.querySelector('input:not([type=hidden]),select,textarea');
      return cut(f && !secret(f, names(f, 'edit')) ? (/^(checkbox|radio)$/.test(f.type) ? (f.checked ? '✓' : '') : valueOf(f)) : t, 2000);
    };
    const list = [];
    for (const t of document.querySelectorAll(SEL)) {
      if (!shown(t) || t.querySelector(SEL)) continue;
      const real = t.localName === 'table', grid = [];
      const lines = (real ? [...t.rows] : [...t.querySelectorAll('[role=row]')]).filter(shown).slice(0, 20_000);
      lines.forEach((tr, y) => {
        const line = grid[y] ??= [];
        let x = 0;
        for (const c of real ? tr.cells : tr.querySelectorAll('[role=cell],[role=gridcell],[role=columnheader],[role=rowheader]')) {
          if (!shown(c)) continue;
          while (line[x] !== undefined) x++;
          const w = Math.min(c.colSpan || +c.getAttribute('aria-colspan') || 1, 100), h = Math.min(c.rowSpan || +c.getAttribute('aria-rowspan') || 1, lines.length - y), s = say(c);
          for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) (grid[y + j] ??= [])[x + i] = s;
          x += w;
        }
      });
      const wide = Math.max(0, ...grid.map((r) => r.length));
      const kept = [...Array(wide).keys()].filter((i) => grid.some((r) => r[i]));
      const rows = grid.map((r) => kept.map((i) => r[i] ?? '')).filter((r) => r.some(Boolean));
      if (rows.length < 2 || kept.length < 2) continue;
      list.push({ title: cut(tidy(t.caption?.textContent || t.getAttribute('aria-label') || '') || byIds(t, 'aria-labelledby') || head(t), 80), rows });
    }
    return { list: [...list, ...cards()] };
  }

  /** 화면이 움직인 횟수, 멎은 지 얼마나 됐는지, 누른 뒤 새 글이 왔는지, 뒤에 있는지, 막 열려서 아직 비어 있는지 */
  const pulse = () => ({ n: moves, still: performance.now() - movedAt, fresh, hidden: document.hidden, bare: performance.now() < 8000 && !!document.querySelector('script[src]') && (document.body?.innerText || '').trim().length < 60 });

  globalThis.__pc = { read, probe, click, set, type, active, key, hover, scroll, at, html, awake, view, place, go, pulse, tables };
})();

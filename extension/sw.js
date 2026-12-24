// 엔진과 크롬 사이. 엔진이 pc-bridge를 거쳐 보낸 일(ops)을 하고 답한다.
// 일을 더하려면 ops에 함수를 하나 넣고 엔진(engine/src/worker/web.rs)에서 부른다.
const HOST = 'io.github.gazuua.pc';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- 연결 ----

let port = null;
function connect() {
  if (port) return;
  const p = chrome.runtime.connectNative(HOST);
  port = p;
  p.onMessage.addListener(async (m) => {
    let r;
    try {
      if (!Object.hasOwn(ops, m.op)) throw new Error(`확장이 모르는 일: ${m.op}. 확장을 새로 고치세요`);
      r = { ok: true, value: (await ops[m.op](m)) ?? null };
    } catch (e) {
      r = { ok: false, error: explain(e) };
    }
    p.postMessage({ id: m.id, ...r });
    if (m.op === 'reload') setTimeout(() => chrome.runtime.reload(), 100);
  });
  p.onDisconnect.addListener(() => {
    void chrome.runtime.lastError; // 엔진이 꺼져 있다
    if (port === p) port = null;
    setTimeout(connect, 3000);
  });
}
// 엔진이 나중에 켜져도 붙게 30초마다 본다. 연결돼 있으면 하는 일이 없다
chrome.alarms.create('link', { periodInMinutes: 0.5 });
chrome.alarms.onAlarm.addListener(connect);
chrome.runtime.onStartup.addListener(connect);
chrome.runtime.onInstalled.addListener(connect);
connect();

function explain(e) {
  const t = String(e?.message || e);
  if (/No tab with id/.test(t)) return '탭이 닫혔음';
  if (/No document with id|No frame with id|Frame with ID|was removed/.test(t)) return '페이지가 바뀜. look을 다시 하세요';
  if (/Cannot access|cannot be scripted|extensions gallery|Missing host permission/.test(t)) return '크롬이 막아 둔 페이지 (설정 · 웹스토어 · 파일 등)';
  if (/error page/.test(t)) return '페이지를 열지 못함 (주소나 연결 오류)';
  return t;
}

/** 페이지가 alert로 멈춰 있으면 답이 오지 않는다 */
const limit = (p, ms) => Promise.race([p, sleep(ms).then(() => { throw new Error('페이지가 답하지 않음. 알림 창이 떠 있을 수 있음'); })]);

// ---- 새로 열린 탭 ----

let born = [], acting = 0;
// tabs.onCreated의 opener는 뒤에 있는 탭에서 열었을 때 틀리다
chrome.webNavigation.onCreatedNavigationTarget.addListener((d) => born.push({ id: d.tabId, opener: d.sourceTabId, at: Date.now() }));

// 페이지에서 누른 새 탭 링크 (page.js의 follow). 사용자가 보던 탭을 가리지 않게 뒤에 연다
let wanted = null;
async function openBehind(from, url) {
  const at = Date.now(), t = await chrome.tabs.create({ url, openerTabId: from.id, index: from.index + 1, active: false });
  born.push({ id: t.id, opener: from.id, at });
}
chrome.runtime.onMessage.addListener((m, from) => {
  if (!from.tab || !/^https?:/.test(m.open || '')) return;
  if (m.own) wanted = { tab: from.tab.id, url: m.open }; else openBehind(from.tab, m.open);
});

// ---- 누른 뒤 나간 통신 ----

// 페이지를 넘기지 않고 내용만 받아 오는 사이트가 많다. 하는 동안만 그 탭의 요청을 센다
let net = null;
function watch(tab) {
  acting ||= Date.now();
  if (net?.tab === tab) return;
  unwatch();
  // 스크립트는 광고가 끝없이 부르기도 해서 따로 센다
  const open = new Set(), code = new Set(), only = { urls: ['<all_urls>'], tabId: tab, types: ['xmlhttprequest', 'script'] };
  const on = (d) => { (d.type === 'script' ? code : open).add(d.requestId); }, off = (d) => { open.delete(d.requestId); code.delete(d.requestId); };
  chrome.webRequest.onBeforeRequest.addListener(on, only);
  chrome.webRequest.onCompleted.addListener(off, only);
  chrome.webRequest.onErrorOccurred.addListener(off, only);
  net = { tab, open, code, stop() { chrome.webRequest.onBeforeRequest.removeListener(on); chrome.webRequest.onCompleted.removeListener(off); chrome.webRequest.onErrorOccurred.removeListener(off); } };
}
function unwatch() { net?.stop(); net = null; }

// ---- 페이지 안에서 하기 (page.js) ----

const inject = (target) => chrome.scripting.executeScript({ target, files: ['page.js'], injectImmediately: true });

async function page(tab, doc, fn, args = [], ms = 6000) {
  const target = doc ? { tabId: tab, documentIds: [doc] } : { tabId: tab };
  const [r] = await limit(inject(target).then(() => chrome.scripting.executeScript({
    target, injectImmediately: true, args: [fn, args],
    func: async (f, a) => { try { return { v: (await globalThis.__pc[f](...a)) ?? null }; } catch (e) { return { e: e.message }; } },
  })), ms);
  if (!r?.result) throw new Error('페이지가 바뀜. look을 다시 하세요');
  if (r.result.e) throw new Error(r.result.e);
  return r.result.v;
}

/** 모든 틀(iframe)에서 */
async function frames(tab, fn, args = [], ms = 4000) {
  const go = (target) => inject(target).then(() => chrome.scripting.executeScript({
    target, injectImmediately: true, args: [fn, args], func: (f, a) => globalThis.__pc[f](...a),
  }));
  let r;
  // 답 없는 광고 틀 하나 때문에 전체가 막히지 않게 한다
  try { r = await limit(go({ tabId: tab, allFrames: true }), ms); } catch (e) {
    if (!/답하지 않음/.test(e.message)) throw e;
    r = await limit(go({ tabId: tab }), ms);
  }
  return r.filter((x) => x.result).sort((a, b) => a.frameId - b.frameId).map((x) => ({ doc: x.documentId, top: x.frameId === 0, ...x.result }));
}

const brief = (t) => ({ id: t.id, title: t.title || '', url: t.url || t.pendingUrl || '', active: t.active, win: t.windowId, loading: t.status === 'loading' });

async function loaded(tab, ms) {
  const end = Date.now() + ms;
  let t = await chrome.tabs.get(tab);
  while (t.status === 'loading' && Date.now() < end) { await sleep(50); t = await chrome.tabs.get(tab); }
  return t;
}

/** 화면이 더 바뀌지 않고 나간 통신도 끝날 때까지. idle = 아무것도 하지 않았다 */
async function quiet(tab, idle) {
  const start = Date.now(), busy = () => net?.tab === tab && net.open.size > 0;
  let last = -1, moved = start;
  for (;;) {
    const p = await page(tab, null, 'pulse', [], 2500).catch((e) => { if (/답하지 않음/.test(e.message)) throw e; return { n: -2 }; });
    const now = Date.now();
    if (p.n !== last) { last = p.n; moved = now; }
    // 뒤에 있는 탭은 타이머가 1초에 한 번만 돈다. 그만큼 지켜봐야 한다. 누른 뒤 새 글이 와서 멎었으면 다 온 것으로 본다
    const came = p.fresh && !(net?.tab === tab && net.code.size);
    if ((now - moved >= (p.hidden && !idle ? 1050 : 120) || came && p.still >= 300) && !busy() && !p.bare) return;
    // 끝나지 않는 통신(실시간 연결 등)이나 계속 움직이는 화면에 붙잡히지 않게
    if (now - start > (busy() || p.bare ? 5000 : p.hidden ? 3000 : 1500)) return;
    await sleep(came ? 60 : p.hidden ? 150 : 120);
  }
}

// ---- 폰의 원격 화면 (engine/src/hand.rs) ----

// 떼어 낸 탭과 그 탭을 몇 칸 폭으로 보여 줄지
const held = new Map();
/** 페이지가 css 폭으로 놓이게 확대한다. 이 탭에만 먹고 같은 사이트의 다른 탭은 그대로다 */
async function widen(tab, css) {
  held.set(tab, css);
  await chrome.tabs.setZoomSettings(tab, { mode: 'automatic', scope: 'per-tab' });
  const { width } = await chrome.tabs.get(tab);
  if (width) await chrome.tabs.setZoom(tab, Math.min(5, Math.max(0.3, width / css)));
}
// 탭마다 정한 배율은 페이지를 넘기면 풀린다
chrome.webNavigation.onCommitted.addListener((d) => { if (d.frameId === 0 && held.has(d.tabId)) widen(d.tabId, held.get(d.tabId)).catch(() => {}); });

/** 도구 줄 없는 창으로 떼어 낸다. 돌려놓을 자리를 돌려준다 */
async function popOut(tab, box, css) {
  const t = await chrome.tabs.get(tab), w = await chrome.windows.get(t.windowId, { populate: true });
  const was = {
    win: w.id, index: t.index, pinned: t.pinned, group: t.groupId, active: t.active, zoom: await chrome.tabs.getZoom(tab),
    next: w.tabs.find((x) => x.active)?.id, state: w.state, box: { left: w.left, top: w.top, width: w.width, height: w.height },
  };
  if (t.pinned) await chrome.tabs.update(tab, { pinned: false });
  const made = await chrome.windows.create({ tabId: tab, type: 'popup', focused: true, ...box });
  // 탭을 떼어 낼 때는 크기를 정해 줘도 앞 창의 크기를 따른다
  await chrome.windows.update(made.id, box);
  await sleep(120);
  await widen(tab, css);
  return was;
}

const seenIn = async (windowId) => (await chrome.tabs.query({ windowId, active: true }))[0]?.id;

const ops = {
  pop: ({ tab, box, css }) => popOut(tab, box, css),

  /** 앞에 온 크롬 창이 보통 창이면 보이는 탭을 떼어 낸다. 로그인하려고 뜬 작은 창은 그대로 둔다 */
  async adopt({ box, css }) {
    const w = await chrome.windows.getLastFocused({ populate: true });
    const t = w.type === 'normal' && w.focused && w.tabs.find((x) => x.active);
    return t ? { tab: t.id, was: await popOut(t.id, box, css) } : null;
  },

  widen: ({ tab, css }) => widen(tab, css),

  async goto({ tab, url }) {
    if (!/^https?:\/\//i.test(url)) throw new Error('http(s) 주소만 열 수 있음');
    await chrome.tabs.update(tab, { url });
  },

  /** 떼어 낸 탭을 제자리로 */
  async unpop({ tab, was }) {
    held.delete(tab);
    if (!(await chrome.tabs.get(tab).catch(() => null))) return;
    await chrome.tabs.setZoomSettings(tab, { mode: 'automatic', scope: 'per-origin' }).catch(() => {});
    await chrome.tabs.setZoom(tab, was.zoom).catch(() => {});
    const home = await chrome.windows.get(was.win).catch(() => null);
    // 작은 창에서는 바로 옮길 수 없어 보통 창을 거친다
    const bounds = home || was.state !== 'normal' ? {} : was.box;
    await chrome.windows.create({ tabId: tab, type: 'normal', focused: !home, ...bounds });
    if (!home) { if (was.state === 'maximized') await chrome.windows.update((await chrome.tabs.get(tab)).windowId, { state: 'maximized' }); }
    else {
      await chrome.tabs.move(tab, { windowId: was.win, index: was.index });
      if (was.group > 0 && chrome.tabs.group) await chrome.tabs.group({ tabIds: tab, groupId: was.group }).catch(() => {});
      if (was.active) await chrome.tabs.update(tab, { active: true });
    }
    if (was.pinned) await chrome.tabs.update(tab, { pinned: true });
  },

  reload: () => chrome.runtime.getManifest().version,

  async tabs() {
    const [all, wins] = await Promise.all([chrome.tabs.query({}), chrome.windows.getAll()]);
    const front = wins.find((w) => w.focused)?.id;
    return all.map((t) => ({ ...brief(t), front: t.active && t.windowId === front }));
  },

  async read({ tab, all }) {
    if ((await chrome.tabs.get(tab)).discarded) { await chrome.tabs.reload(tab); await sleep(200); await loaded(tab, 10_000); }
    const parts = await frames(tab, 'read', [!!all]);
    return { ...brief(await chrome.tabs.get(tab)), frames: parts };
  },

  /** 페이지 안의 표를 칸 그대로 */
  async table({ tab }) {
    if ((await chrome.tabs.get(tab)).discarded) { await chrome.tabs.reload(tab); await sleep(200); await loaded(tab, 10_000); }
    return (await frames(tab, 'tables', [], 15_000)).flatMap((f) => f.list);
  },

  /** 틀 하나에서 page.js의 함수 부르기 */
  async act({ tab, doc, fn, args }) {
    watch(tab);
    return page(tab, doc, fn, args);
  },

  /** 포커스가 있는 칸 */
  async active({ tab }) {
    return (await frames(tab, 'active')).at(-1) || null;
  },

  /** 하던 일이 끝나고 화면이 잠잠해질 때까지 */
  async settle({ tab, wait = 10_000 }) {
    const from = (acting || Date.now()) - 50, idle = !acting;
    const was = await chrome.tabs.get(tab);
    acting = 0;
    const child = () => born.findLast((b) => b.opener === tab && b.at >= from)?.id;
    await sleep(120);
    let now = child() ?? tab, t;
    for (;;) {
      t = await loaded(now, wait);
      await quiet(now, idle);
      // 새 탭은 늦게 생기기도 한다 (쿠팡의 상품)
      const late = child();
      if (late && late !== now) { now = late; continue; }
      // 새 탭으로 열릴 링크를 눌렀는데 아무 데도 가지 않았으면 막힌 것이다
      if (now !== tab || wanted?.tab !== tab || t.url !== was.url) break;
      await openBehind(t, wanted.url);
      wanted = null;
      now = child();
    }
    born = [];
    wanted = null;
    unwatch();
    return { ...brief(await chrome.tabs.get(now)), opened: now !== tab, slow: t.status === 'loading' };
  },

  async open({ url, tab }) {
    if (!/^https?:\/\//i.test(url)) throw new Error('http(s) 주소만 열 수 있음');
    // 사용자가 보던 탭을 가리지 않게 뒤에 연다. 앞으로 가져오려면 focus
    const t = tab ? await chrome.tabs.update(tab, { url }) : await chrome.tabs.create({ url, active: false });
    watch(t.id);
    await sleep(150);
    return brief(await loaded(t.id, 20_000));
  },

  async nav({ tab, to }) {
    watch(tab);
    const n = { back: -1, forward: 1 }[to];
    // tabs.goBack은 사람이 누르지 않고 넘어간 페이지를 건너뛴다
    if (n) await page(tab, null, 'go', [n]).catch(() => (n < 0 ? chrome.tabs.goBack(tab) : chrome.tabs.goForward(tab)));
    else if (to === 'reload') await chrome.tabs.reload(tab);
    else if (to === 'close') await chrome.tabs.remove(tab);
  },

  /** was = 그 창에서 원래 보이던 탭 */
  async front({ tab }) {
    const was = await seenIn((await chrome.tabs.get(tab)).windowId);
    const t = await chrome.tabs.update(tab, { active: true });
    const w = await chrome.windows.get(t.windowId);
    await chrome.windows.update(t.windowId, w.state === 'minimized' ? { state: 'normal', focused: true } : { focused: true });
    return { ...brief(t), was };
  },

  /** 창은 그대로 두고 보이는 탭만 바꾼다 */
  show: async ({ tab }) => { await chrome.tabs.update(tab, { active: true }).catch(() => {}); },

  /** 앞에 온 탭이 정말 보이는지. 스크립트를 못 넣는 페이지는 보인다고 본다 */
  awake: ({ tab, ms }) => page(tab, null, 'awake', [ms]).catch(() => true),

  async shot({ tab, max }) {
    const t = await chrome.tabs.get(tab), was = await seenIn(t.windowId);
    if (!t.active) { await chrome.tabs.update(tab, { active: true }); await sleep(250); }
    // 보이는 탭만 찍을 수 있다. 찍고 나면 보던 탭으로 되돌린다
    const url = await chrome.tabs.captureVisibleTab(t.windowId, { format: 'png' }).finally(() => { if (!t.active && was) return chrome.tabs.update(was, { active: true }).catch(() => {}); });
    const img = await createImageBitmap(await (await fetch(url)).blob());
    const k = Math.min(1, max / Math.max(img.width, img.height));
    const c = new OffscreenCanvas(Math.max(1, Math.round(img.width * k)), Math.max(1, Math.round(img.height * k)));
    const g = c.getContext('2d');
    g.imageSmoothingQuality = 'high';
    g.drawImage(img, 0, 0, c.width, c.height);
    const b = new Uint8Array(await (await c.convertToBlob({ type: 'image/png' })).arrayBuffer());
    let hex = '';
    for (const x of b) hex += x.toString(16).padStart(2, '0');
    const v = await page(tab, null, 'view');
    return { w: c.width, h: c.height, scale: c.width / v.w, hex };
  },
};

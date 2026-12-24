//! 사용자가 폰에서 이 PC의 창을 직접 보고 누르는 통로. 로그인 · 캡차 · 인증처럼 Claude가 하지 않는 일에 쓴다.
//! 등록된 폰의 지문 서명으로만 열리고, 그때 나눈 일회용 열쇠로 화면과 입력을 잠근다.
//! 여기로 온 입력은 사용자가 한 것이라 승인을 묻지 않는다. 그래서 `pc`나 중계가 입력을 넣을 길을 만들면 안 된다.
use crate::chrome::Link;
use crate::desk::{Card, Desk};
use crate::phone::{hex, unhex};
use crate::uia::{Focus, Uia, squeeze};
use crate::win::{self, Hwnd};
use crate::worker::STOP;
use crate::{input, shot};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use p256::pkcs8::{DecodePublicKey, EncodePublicKey};
use p256::{PublicKey, SecretKey, ecdh::diffie_hellman};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};

type R<T> = Result<T, String>;

/// 폰이 이만큼 보지 않으면 끝낸다. 문자로 온 번호를 보러 나갔다 올 시간은 준다
const AWAY: Duration = Duration::from_secs(180);
/// 바뀐 것이 없을 때 답을 붙잡아 두는 시간
const HOLD: Duration = Duration::from_secs(8);
/// 보내는 그림의 긴 쪽
const LONG: usize = 2000;
/// 폰에 맞춘 창의 높이
const TALL: f64 = 1200.0;
const NO_SHOT: &str = "창을 찍을 수 없음";
const KEYS: [&str; 13] = ["enter", "backspace", "tab", "shift+tab", "esc", "delete", "up", "down", "left", "right", "pageup", "pagedown", "ctrl+a"];
const GONE: &str = "원격 화면이 끝남";
const PICK: &str = "「화면」에서 볼 창을 고르세요";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

// ---- 열쇠 ----

/// 받을 때와 보낼 때의 열쇠가 다르다. 번호(nonce)는 다시 쓰이지 않게 늘 커지기만 한다.
pub(crate) struct Keys { up: Aes256Gcm, down: Aes256Gcm, sent: AtomicU64, got: Mutex<u64> }

fn nonce(n: u64) -> [u8; 12] {
    let mut b = [0; 12];
    b[4..].copy_from_slice(&n.to_be_bytes());
    b
}

impl Keys {
    pub(crate) fn new(shared: &[u8], body: &str, phone: &str) -> Keys {
        let key = |way: &str| {
            let mut h = Sha256::new();
            for part in [format!("pc-hand {way}\n").as_bytes(), shared, &Sha256::digest(body.as_bytes()), phone.as_bytes()] { h.update(part); }
            Aes256Gcm::new(&h.finalize())
        };
        Keys { up: key("up"), down: key("down"), sent: AtomicU64::new(0), got: Mutex::new(0) }
    }

    /// 번호 여덟 바이트 뒤에 잠근 내용. `tag`는 무엇에 대한 답인지.
    pub(crate) fn seal(&self, tag: &str, text: &[u8]) -> Vec<u8> {
        let n = self.sent.fetch_add(1, SeqCst) + 1;
        let c = self.down.encrypt(&nonce(n).into(), Payload { msg: text, aad: tag.as_bytes() }).unwrap_or_default();
        [&n.to_be_bytes()[..], &c].concat()
    }

    /// 같은 번호나 지난 번호는 받지 않는다. 엿들은 입력을 다시 넣을 수 없다.
    pub(crate) fn open(&self, n: u64, data: &[u8]) -> R<Vec<u8>> {
        let mut last = lock(&self.got);
        if n <= *last { return Err("이미 받은 입력".into()); }
        let t = self.up.decrypt(&nonce(n).into(), Payload { msg: data, aad: b"input" }).map_err(|_| "열쇠가 맞지 않음")?;
        *last = n;
        Ok(t)
    }
}

/// 엔진 쪽 일회용 열쇠 한 벌 (비밀, 공개 16진수).
pub fn pair() -> (SecretKey, String) {
    loop {
        let mut b = [0; 32];
        getrandom::fill(&mut b).expect("난수를 만들 수 없음");
        if let Ok(k) = SecretKey::from_slice(&b) && let Ok(d) = k.public_key().to_public_key_der() { return (k, hex(d.as_bytes())); }
    }
}

// ---- 무엇을 보여 줄지 ----

#[derive(Clone, Debug, PartialEq)]
pub enum Aim {
    /// 크롬이 부르는 탭 번호
    Tab(i64),
    Win(Hwnd),
    /// 사용자가 목록에서 고른다. 고르기 전에는 아무것도 찍지 않는다
    Pick,
    /// 열려 있던 화면을 이어서 (앱이 꺼졌다 켜짐)
    Same,
}

pub struct Offer { pub card: Card, pub secret: SecretKey, pub aim: Aim }

/// 떼어 낸 크롬 탭 하나. `was`는 돌려놓을 자리
struct Popped { hwnd: Hwnd, tab: i64, was: Value }

#[derive(Default)]
struct View { at: RECT, id: u64, seq: u64, w: usize, h: usize, px: Vec<u8>, focus: u8, title: String }

struct Live {
    sid: String,
    card: Card,
    keys: Keys,
    /// 폰에서 그림이 들어갈 자리의 폭과 높이
    size: (f64, f64),
    /// 보고 있는 창. 아직 고르지 않았으면 0
    main: AtomicIsize,
    /// 시작할 때 이미 있던 창
    known: Mutex<HashSet<Hwnd>>,
    /// 사용자가 고른 앱(프로세스). 다른 앱의 창은 새로 떠도 보지도 누르지도 않는다
    apps: Mutex<HashSet<u32>>,
    popped: Mutex<Vec<Popped>>,
    view: Mutex<View>,
    focus: Arc<AtomicU64>,
    probe: Sender<()>,
    seen: Mutex<Instant>,
    /// 사용자가 마지막으로 누른 때
    touched: Mutex<Instant>,
    held: AtomicBool,
    over: AtomicBool,
}

pub struct Hand { offers: Mutex<Vec<Offer>>, live: Mutex<Option<Arc<Live>>>, link: Arc<Link>, desk: Arc<Desk> }

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Event {
    Tap { x: f64, y: f64, v: u64 },
    Down { x: f64, y: f64, v: u64 },
    Move { x: f64, y: f64, v: u64 },
    Up,
    Wheel { x: f64, y: f64, v: u64, dx: f64, dy: f64 },
    Text { s: String },
    Key { k: String },
    Nav { to: String },
    Open { url: String },
    /// 페이지를 폰 폭으로 볼지 PC 폭으로 볼지
    Wide { on: bool },
    /// 볼 수 있는 탭과 창
    List,
    Go { to: String },
    End { ok: bool },
}

impl Hand {
    pub fn new(link: Arc<Link>, desk: Arc<Desk>) -> Hand {
        Hand { offers: Mutex::default(), live: Mutex::default(), link, desk }
    }

    pub fn offer(&self, o: Offer) {
        let mut v = lock(&self.offers);
        v.push(o);
        // 폰이 부른 채 열지 않은 것이 쌓이지 않게
        if v.len() > 4 { v.remove(0); }
    }

    /// 서명할 글. 맞는 서명일 때만 `take`로 꺼낸다.
    pub fn body(&self, code: &str) -> Option<String> { lock(&self.offers).iter().find(|o| o.card.code == code).map(|o| o.card.body.clone()) }

    pub fn take(&self, code: &str) -> Option<Offer> {
        let mut v = lock(&self.offers);
        v.iter().position(|o| o.card.code == code).map(|i| v.remove(i))
    }

    pub fn busy(&self) -> bool { lock(&self.live).is_some() }

    fn get(&self, sid: &str) -> R<Arc<Live>> {
        lock(&self.live).as_ref().filter(|l| l.sid == sid && !l.over.load(SeqCst)).cloned().ok_or(GONE.into())
    }

    /// 서명을 확인한 뒤에만 부른다. `phone`은 폰이 이번에 만든 공개 열쇠.
    pub fn open(self: &Arc<Self>, o: Offer, phone: &str, size: (f64, f64)) -> R<()> {
        let theirs = unhex(phone).and_then(|k| PublicKey::from_public_key_der(&k).ok()).ok_or("열쇠가 아님")?;
        let shared = diffie_hellman(o.secret.to_nonzero_scalar(), theirs.as_affine());
        let keys = Keys::new(shared.raw_secret_bytes(), &o.card.body, phone);
        if STOP.load(SeqCst) { return Err("정지 상태".into()); }
        if win::locked() { return Err("PC가 잠겨 있음".into()); }
        let old = lock(&self.live).take();
        if let Some(l) = &old {
            l.over.store(true, SeqCst);
            // 끌다가 끊겼으면 떼어 줄 사람이 없다
            if l.held.swap(false, SeqCst) { let _ = input::button(false); }
        }
        // 화면이 꺼져 있으면 크롬이 그리지 않는다
        input::wake();
        let (focus, probe) = watch_focus();
        let size = (size.0.clamp(280.0, 1000.0), size.1.clamp(280.0, 1400.0));
        let now = || Mutex::new(Instant::now());
        let mut l = Live {
            sid: o.card.code.clone(), card: o.card, keys, size, main: AtomicIsize::new(0), known: Mutex::default(), apps: Mutex::default(), popped: Mutex::default(),
            view: Mutex::default(), focus, probe, seen: now(), touched: now(), held: AtomicBool::new(false), over: AtomicBool::new(false),
        };
        match (o.aim, old) {
            (Aim::Same, Some(old)) => {
                l.card = old.card.clone();
                l.main = AtomicIsize::new(old.main.load(SeqCst));
                l.known = Mutex::new(std::mem::take(&mut lock(&old.known)));
                l.apps = Mutex::new(std::mem::take(&mut lock(&old.apps)));
                l.popped = Mutex::new(std::mem::take(&mut lock(&old.popped)));
            }
            (aim, old) => {
                if let Some(old) = old { self.put_back(&old); self.desk.close(old.card.clone(), "완료", true, "사용자가 다른 화면을 엶".into()); }
                *lock(&l.known) = win::all().into_iter().collect();
                let aim = if aim == Aim::Same { self.seen_tab().unwrap_or(Aim::Pick) } else { aim };
                if let Err(e) = self.show(&l, &aim) { self.put_back(&l); return Err(e); }
            }
        }
        self.desk.live(&l.card.code);
        let l = Arc::new(l);
        *lock(&self.live) = Some(l.clone());
        let me = self.clone();
        std::thread::spawn(move || me.keep(&l));
        Ok(())
    }

    /// 크롬에서 지금 보이는 탭.
    pub fn seen_tab(&self) -> R<Aim> {
        let v = self.link.call("tabs", json!({}), Duration::from_secs(5))?;
        let tabs = v.as_array().ok_or("탭이 없음")?;
        tabs.iter().find(|t| t["front"] == true).or(tabs.iter().find(|t| t["active"] == true)).and_then(|t| t["id"].as_i64()).map(Aim::Tab).ok_or("탭이 없음".into())
    }

    /// 끝날 때까지 지켜본다. 그동안 모니터가 꺼지지 않게 한다.
    fn keep(&self, l: &Arc<Live>) {
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
        while !l.over.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(300));
            if STOP.load(SeqCst) { self.finish(l, "정지", false, "정지 단축키로 끝남"); }
            // 끄는 동안 폰이 끊기면 단추가 눌린 채 남는다
            else if l.held.load(SeqCst) && lock(&l.touched).elapsed() > Duration::from_secs(8) { l.held.store(false, SeqCst); let _ = input::button(false); }
            else if lock(&l.seen).elapsed() > AWAY { self.finish(l, "끊김", false, "폰과 연결이 끊겨 끝남. 어디까지 했는지 look으로 확인하세요"); }
        }
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }

    fn finish(&self, l: &Arc<Live>, end: &str, ok: bool, text: &str) {
        if l.over.swap(true, SeqCst) { return; }
        if l.held.swap(false, SeqCst) { let _ = input::button(false); }
        self.put_back(l);
        let mut now = lock(&self.live);
        if now.as_ref().is_some_and(|x| Arc::ptr_eq(x, l)) { *now = None; }
        drop(now);
        self.desk.close(l.card.clone(), end, ok, text.into());
    }

    fn put_back(&self, l: &Live) {
        for p in std::mem::take(&mut *lock(&l.popped)).into_iter().rev() {
            let _ = self.link.call("unpop", json!({ "tab": p.tab, "was": p.was }), Duration::from_secs(5));
        }
    }

    // ---- 창 ----

    /// 폰에 맞춘 창의 자리 (크롬이 쓰는 단위). 폰과 같은 비율로 크게 띄우고 글자를 키운다.
    fn frame_box(l: &Live) -> Value {
        let (r, k) = win::work_area();
        let tall = (r.bottom - r.top) as f64 / k;
        let h = tall.min(TALL);
        let w = ((h - 32.0) * l.size.0 / l.size.1).max(400.0);
        json!({ "left": (r.left as f64 / k + 40.0) as i64, "top": (r.top as f64 / k) as i64, "width": w as i64, "height": h as i64 })
    }

    fn show(&self, l: &Live, aim: &Aim) -> R<()> {
        match aim {
            Aim::Win(w) => { win::activate(*w)?; Self::hold(l, *w); }
            Aim::Tab(id) => {
                let v = self.link.call("pop", json!({ "tab": id, "box": Self::frame_box(l), "css": l.size.0 }), Duration::from_secs(8))?;
                self.caught(l, *id, v)?;
            }
            Aim::Pick | Aim::Same => {}
        }
        *lock(&l.touched) = Instant::now();
        Ok(())
    }

    /// 방금 떼어 낸 탭의 창을 찾는다. 시작할 때 없던 크롬 창이다.
    fn caught(&self, l: &Live, tab: i64, was: Value) -> R<()> {
        lock(&l.popped).push(Popped { hwnd: 0, tab, was });
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(4) {
            let mine: Vec<Hwnd> = lock(&l.popped).iter().map(|p| p.hwnd).collect();
            let known = lock(&l.known).clone();
            if let Some(w) = win::list().into_iter().find(|w| w.app == "chrome" && !known.contains(&w.hwnd) && !mine.contains(&w.hwnd)) {
                win::activate(w.hwnd)?;
                if let Some(p) = lock(&l.popped).last_mut() { p.hwnd = w.hwnd; }
                Self::hold(l, w.hwnd);
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        Err("크롬 창을 찾지 못함".into())
    }

    fn hold(l: &Live, w: Hwnd) {
        l.main.store(w, SeqCst);
        lock(&l.apps).insert(win::pid_of(w));
    }

    /// 보고 누를 수 있는 창인지: 고른 창, 고른 앱이 새로 띄운 창, 새로 뜬 크롬 창.
    fn ours(l: &Live, w: Hwnd) -> bool {
        let main = l.main.load(SeqCst);
        if main == 0 || w == 0 { return false; }
        if w == main { return true; }
        if lock(&l.known).contains(&w) { return false; }
        let apps = lock(&l.apps);
        apps.contains(&win::pid_of(w)) || win::owners(w).into_iter().any(|o| apps.contains(&win::pid_of(o))) || win::is_browser(w)
    }

    /// 지금 보여 줄 창. 사용자가 고른 창, 거기서 새로 뜬 창, 누른 뒤에 앞으로 온 크롬만.
    fn front(&self, l: &Live) -> R<Hwnd> {
        let (f, main) = (win::foreground(), l.main.load(SeqCst));
        if main == 0 { return Err(PICK.into()); }
        if f == main { return Ok(f); }
        if win::usable(f) {
            let fresh = Self::ours(l, f);
            if fresh && !win::is_browser(f) { return Ok(f); }
            // 로그인 단추가 브라우저를 열거나 링크가 새 탭으로 열렸다. 그 탭도 폰에 맞춘다
            if win::is_browser(f) && (fresh || lock(&l.touched).elapsed() < Duration::from_secs(20)) {
                if lock(&l.popped).iter().any(|p| p.hwnd == f) { return Ok(f); }
                let v = self.link.call("adopt", json!({ "box": Self::frame_box(l), "css": l.size.0 }), Duration::from_secs(8)).unwrap_or_default();
                if let Some(id) = v["tab"].as_i64() {
                    let before = main;
                    self.caught(l, id, v["was"].clone())?;
                    let now = l.main.load(SeqCst);
                    // 앱의 로그인이면 끝난 뒤 앱으로 돌아가야 한다
                    if win::usable(before) { lock(&l.known).remove(&before); }
                    return Ok(now);
                }
                if fresh { return Ok(f); }
            }
        }
        if win::usable(main) { win::activate(main)?; return Ok(main); }
        // 보던 창이 닫혔다. 여기서 뜬 다른 창이 있으면 그리로
        let next = lock(&l.popped).iter().rev().map(|p| p.hwnd).find(|w| win::usable(*w))
            .or_else(|| win::list().into_iter().find(|w| !w.minimized && Self::ours(l, w.hwnd)).map(|w| w.hwnd)).ok_or("창이 닫힘")?;
        Self::hold(l, next);
        win::activate(next)?;
        Ok(next)
    }

    fn tab_of(&self, l: &Live) -> R<i64> {
        let f = win::foreground();
        let v = lock(&l.popped);
        v.iter().find(|p| p.hwnd == f).or(v.last()).map(|p| p.tab).ok_or("웹 화면이 아님".into())
    }

    // ---- 보내기 ----

    /// `since` 다음 그림. 바뀐 것이 없으면 바뀔 때까지 붙잡아 둔다.
    pub fn frame(&self, sid: &str, since: u64) -> R<Vec<u8>> {
        let (l, t) = (self.get(sid)?, Instant::now());
        loop {
            *lock(&l.seen) = Instant::now();
            match self.shoot(&l, since) {
                Ok(Some(m)) => return Ok(l.keys.seal("frame", &m)),
                Ok(None) if t.elapsed() > HOLD => return Ok(l.keys.seal("frame", &pack(&json!({ "s": since }), &[]))),
                Ok(None) => {}
                Err(e) if l.over.load(SeqCst) => return Err(if e.is_empty() { GONE.into() } else { GONE.to_string() }),
                Err(e) if e == "창이 닫힘" => { self.finish(&l, "완료", true, "창이 닫혀 끝남. look으로 확인하세요"); return Err(GONE.into()); }
                // 닫히는 중인 창은 잠깐 앞에 남아 있다. 곧 돌아갈 창이 앞으로 온다
                Err(e) if e == NO_SHOT && t.elapsed() < Duration::from_secs(1) => {}
                Err(e) => return Ok(l.keys.seal("frame", &pack(&json!({ "s": since, "e": e, "pick": l.main.load(SeqCst) == 0 }), &[]))),
            }
            std::thread::sleep(Duration::from_millis(30));
            if l.over.load(SeqCst) { return Err(GONE.into()); }
        }
    }

    fn shoot(&self, l: &Live, since: u64) -> R<Option<Vec<u8>>> {
        let mut v = lock(&l.view);
        if win::locked() { return Err("PC가 잠겨 있음".into()); }
        let w = self.front(l)?;
        let at = win::with_popups(w);
        let (cw, ch) = ((at.right - at.left).max(0) as usize, (at.bottom - at.top).max(0) as usize);
        if cw < 2 || ch < 2 { return Err(NO_SHOT.into()); }
        let k = (LONG as f64 / cw.max(ch) as f64).min(1.0);
        let (nw, nh) = (((cw as f64 * k) as usize).max(1), ((ch as f64 * k) as usize).max(1));
        let px = shot::shrink(&shot::screen(at)?, cw, ch, nw, nh);
        let (focus, title) = (l.focus.load(SeqCst) as u8, squeeze(&win::title(w), 80));
        let moved = v.at != at;
        let full = moved || v.seq != since || (v.w, v.h) != (nw, nh);
        let area = if full { Some((0, 0, nw, nh)) } else { changed(&v.px, &px, nw, nh) };
        if area.is_none() && v.focus == focus && v.title == title { return Ok(None); }
        if moved { v.id += 1; }
        v.seq += 1;
        let mut head = json!({ "s": v.seq, "v": v.id, "w": nw, "h": nh, "f": focus, "t": title, "web": win::is_browser(w) });
        let mut jpg = vec![];
        if let Some((x, y, w, h)) = area {
            head["x"] = x.into();
            head["y"] = y.into();
            let part: Vec<u8> = (y..y + h).flat_map(|r| &px[(r * nw + x) * 3..(r * nw + x + w) * 3]).copied().collect();
            jpeg_encoder::Encoder::new(&mut jpg, if w * h < 60_000 { 88 } else { 74 })
                .encode(&part, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).map_err(|e| e.to_string())?;
        }
        (v.at, v.w, v.h, v.px, v.focus, v.title) = (at, nw, nh, px, focus, title);
        Ok(Some(pack(&head, &jpg)))
    }

    // ---- 받기 ----

    pub fn input(&self, sid: &str, n: u64, data: &str) -> R<Vec<u8>> {
        let l = self.get(sid)?;
        let text = l.keys.open(n, &unhex(data).ok_or("형식 오류")?)?;
        let events: Vec<Event> = serde_json::from_slice(&text).map_err(|_| "형식 오류")?;
        *lock(&l.seen) = Instant::now();
        let mut out = json!({ "ok": true });
        for e in events {
            match self.play(&l, e) {
                Ok(Value::Null) => {}
                Ok(v) => out["value"] = v,
                Err(e) => { out = json!({ "ok": false, "text": e }); break; }
            }
        }
        // 끌던 중에 막혔으면 뒤따르던 「떼기」도 버려진다
        if out["ok"] == false && l.held.swap(false, SeqCst) { let _ = input::button(false); }
        Ok(l.keys.seal(&format!("input {n}"), out.to_string().as_bytes()))
    }

    /// 그림의 자리를 화면의 자리로. 그새 창이 바뀌었으면 엉뚱한 곳을 누르지 않게 버린다.
    fn spot(&self, l: &Live, x: f64, y: f64, id: u64) -> R<(i32, i32)> {
        let v = lock(&l.view);
        if v.id != id || v.w == 0 { return Err("화면이 바뀜".into()); }
        if !Self::ours(l, win::foreground()) { return Err("화면이 바뀜".into()); }
        let k = (v.at.right - v.at.left) as f64 / v.w as f64;
        Ok((v.at.left + (x.clamp(0.0, v.w as f64 - 1.0) * k) as i32, v.at.top + (y.clamp(0.0, v.h as f64 - 1.0) * k) as i32))
    }

    fn play(&self, l: &Arc<Live>, e: Event) -> R<Value> {
        if STOP.load(SeqCst) { return Err("정지 상태".into()); }
        let keyboard = || if Self::ours(l, win::foreground()) { Ok(()) } else { Err("화면이 바뀜".to_string()) };
        if !matches!(e, Event::List | Event::End { .. }) { *lock(&l.touched) = Instant::now(); }
        match e {
            Event::Tap { x, y, v } => {
                let (x, y) = self.spot(l, x, y, v)?;
                input::move_to(x, y)?;
                input::click(false, 1)?;
                let _ = l.probe.send(());
            }
            Event::Down { x, y, v } => {
                let (x, y) = self.spot(l, x, y, v)?;
                input::move_to(x, y)?;
                input::button(true)?;
                l.held.store(true, SeqCst);
            }
            // 끄는 동안의 움직임까지 봐야 하는 페이지가 있다 (밀어서 맞추는 캡차). 진짜 움직임으로 보낸다
            Event::Move { x, y, v } => { let (x, y) = self.spot(l, x, y, v)?; input::glide_to(x, y)?; std::thread::sleep(Duration::from_millis(8)); }
            Event::Up => if l.held.swap(false, SeqCst) { input::button(false)?; let _ = l.probe.send(()); },
            Event::Wheel { x, y, v, dx, dy } => { let (x, y) = self.spot(l, x, y, v)?; input::move_to(x, y)?; input::wheel_by(dx.clamp(-6000.0, 6000.0) as i32, dy.clamp(-6000.0, 6000.0) as i32)?; }
            Event::Text { s } => {
                keyboard()?;
                for c in s.chars().take(4000) {
                    input::text(c.encode_utf8(&mut [0; 4]))?;
                    std::thread::sleep(Duration::from_millis(8));
                }
            }
            Event::Key { k } => {
                if !KEYS.contains(&k.as_str()) { return Err("보낼 수 없는 키".into()); }
                keyboard()?;
                input::press(&input::parse(&k)?)?;
                let _ = l.probe.send(());
            }
            Event::Nav { to } => { keyboard()?; input::press(&input::parse(match to.as_str() { "back" => "alt+left", "forward" => "alt+right", _ => "f5" })?)?; }
            Event::Open { url } => {
                let url = if url.contains("://") { url } else { format!("https://{url}") };
                self.link.call("goto", json!({ "tab": self.tab_of(l)?, "url": url }), Duration::from_secs(5))?;
            }
            Event::Wide { on } => { self.link.call("widen", json!({ "tab": self.tab_of(l)?, "css": if on { 1100.0 } else { l.size.0 } }), Duration::from_secs(5))?; }
            Event::List => return Ok(self.list(l)),
            Event::Go { to } => {
                let aim = match to.split_at_checked(1) {
                    Some(("t", n)) => n.parse().map(Aim::Tab).ok(),
                    Some(("w", n)) => n.parse().map(Aim::Win).ok(),
                    _ => None,
                }.ok_or("없는 화면")?;
                let _view = lock(&l.view);
                // 이미 떼어 낸 탭이면 그 창을 앞으로
                let there = match &aim { Aim::Tab(id) => lock(&l.popped).iter().find(|p| p.tab == *id && win::usable(p.hwnd)).map(|p| p.hwnd), _ => None };
                match there { Some(w) => self.show(l, &Aim::Win(w))?, None => self.show(l, &aim)? }
            }
            Event::End { ok } => if ok { self.finish(l, "완료", true, "사용자가 마쳤음. look으로 이어서 하세요") } else { self.finish(l, "그만둠", false, "사용자가 하지 않고 닫음") },
        }
        Ok(Value::Null)
    }

    fn list(&self, l: &Live) -> Value {
        let tabs = self.link.call("tabs", json!({}), Duration::from_secs(5)).unwrap_or_default();
        let main = l.main.load(SeqCst);
        let now = lock(&l.popped).iter().find(|p| p.hwnd == main).map(|p| p.tab);
        let mut v: Vec<Value> = tabs.as_array().into_iter().flatten().filter(|t| t["url"].as_str().is_some_and(|u| u.starts_with("http"))).map(|t| {
            let host = t["url"].as_str().and_then(|u| u.split('/').nth(2)).unwrap_or("");
            json!({ "id": format!("t{}", t["id"]), "title": t["title"], "sub": host, "on": t["id"].as_i64() == now })
        }).collect();
        v.extend(win::list().into_iter().filter(|w| !win::is_browser(w.hwnd)).map(|w| json!({ "id": format!("w{}", w.hwnd), "title": w.title, "sub": w.app, "on": w.hwnd == main })));
        v.into()
    }
}

/// 머리글(JSON) 길이 두 바이트 · 머리글 · 그림
fn pack(head: &Value, jpg: &[u8]) -> Vec<u8> {
    let h = head.to_string();
    [&(h.len() as u16).to_be_bytes()[..], h.as_bytes(), jpg].concat()
}

/// 달라진 곳을 모두 담는 네모 (x, y, 폭, 높이).
fn changed(a: &[u8], b: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let row = |v: &[u8], y: usize| -> std::ops::Range<usize> { debug_assert!(v.len() >= (y + 1) * w * 3); y * w * 3..(y + 1) * w * 3 };
    let same = |y: usize| a[row(a, y)] == b[row(b, y)];
    let top = (0..h).find(|y| !same(*y))?;
    let end = (top..h).rev().find(|y| !same(*y))? + 1;
    let (mut l, mut r) = (w, 0);
    for y in top..end {
        let (p, q) = (&a[row(a, y)], &b[row(b, y)]);
        if let Some(i) = p.iter().zip(q).take(l * 3).position(|(x, y)| x != y) { l = i / 3; }
        if let Some(i) = p.iter().zip(q).skip(r * 3).rposition(|(x, y)| x != y) { r += i / 3 + 1; }
    }
    // 압축이 번지지 않게 여덟 칸 단위로 넓힌다
    let (x, y) = (l / 8 * 8, top / 8 * 8);
    Some((x, y, r.next_multiple_of(8).min(w) - x, end.next_multiple_of(8).min(h) - y))
}

/// 누른 뒤 글자를 넣을 칸에 들어갔는지 본다. 폰이 자판을 띄우는 데 쓴다. 칸의 이름이나 내용은 보지 않는다.
fn watch_focus() -> (Arc<AtomicU64>, Sender<()>) {
    let (now, (tx, rx)) = (Arc::new(AtomicU64::new(0)), channel::<()>());
    let to = now.clone();
    std::thread::spawn(move || {
        let Ok(uia) = Uia::new() else { return };
        while rx.recv().is_ok() {
            for ms in [120, 350, 800] {
                std::thread::sleep(Duration::from_millis(ms));
                while rx.try_recv().is_ok() {}
                to.store(match uia.focus() { Focus::Other => 0, Focus::Text => 1, Focus::Password => 2 }, SeqCst);
            }
        }
    });
    (now, tx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_input_with_the_right_key() {
        let k = Keys::new(b"shared", "body", "phone");
        let seal = |k: &Keys, n: u64| k.up.encrypt(&nonce(n).into(), Payload { msg: b"hi", aad: b"input" }).unwrap();
        let c = seal(&k, 5);
        assert_eq!(k.open(5, &c).unwrap(), b"hi");
        assert!(k.open(5, &c).is_err(), "다시 넣기");
        assert!(k.open(6, &c).is_err(), "번호만 바꾸기");
        assert!(k.open(4, &seal(&k, 4)).is_err(), "지난 번호");
        for other in [Keys::new(b"other", "body", "phone"), Keys::new(b"shared", "body2", "phone"), Keys::new(b"shared", "body", "phone2")] {
            assert!(k.open(9, &seal(&other, 9)).is_err());
        }
        assert!(k.open(7, &seal(&k, 7)).is_ok(), "틀린 것이 끼어들어도 이어짐");
    }

    #[test]
    fn frames_are_numbered() {
        let k = Keys::new(b"shared", "body", "phone");
        let (a, b) = (k.seal("frame", b"x"), k.seal("frame", b"x"));
        assert_ne!(a, b);
        assert_eq!(a[..8], 1u64.to_be_bytes());
        assert_eq!(k.down.decrypt(&nonce(2).into(), Payload { msg: &b[8..], aad: b"frame" }).unwrap(), b"x");
        assert!(k.down.decrypt(&nonce(2).into(), Payload { msg: &b[8..], aad: b"input 1" }).is_err());
    }

    #[test]
    fn changed_area() {
        let (w, h) = (40, 30);
        let a = vec![0u8; w * h * 3];
        assert_eq!(changed(&a, &a, w, h), None);
        let mut b = a.clone();
        b[(10 * w + 17) * 3] = 9;
        assert_eq!(changed(&a, &b, w, h), Some((16, 8, 8, 8)));
        b[(29 * w + 39) * 3 + 2] = 9;
        assert_eq!(changed(&a, &b, w, h), Some((16, 8, 24, 22)));
        b[0] = 1;
        assert_eq!(changed(&a, &b, w, h), Some((0, 0, 40, 30)));
    }
}

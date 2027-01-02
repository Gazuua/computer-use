//! 조작할 안드로이드 폰과의 연결. 폰 앱(phone/ctl)이 요청을 하나 걸어 두면 그 답에 일을 실어 보내고, 폰은 다음 요청에 결과를 싣는다.
//! 등록한 열쇠로 서명한 폰만 붙는다. 오가는 것은 붙을 때 나눈 일회용 열쇠로 잠그므로 중계는 내용을 모른다.
use crate::hand::{Keys, pair};
use crate::phone::{Phone, random_hex, unhex};
use crate::worker::STOP;
use p256::ecdh::diffie_hellman;
use p256::pkcs8::DecodePublicKey;
use p256::PublicKey;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

type R<T> = Result<T, String>;

pub const GONE: &str = "연결이 바뀜";
pub const NEW: &str = "등록 전";
/// 폰 앱이 하는 말. 사용자가 다시 허용할 때까지는 무엇을 시켜도 이 답이다
const PAUSED: &str = "사용자가 폰에서 멈춤";
/// 사용자가 「폰 쓰기」를 눌렀다. 「PC 이어서」를 누르면 풀린다
pub const LENT: &str = "사용자가 폰을 쓰는 중";
const LENT_HOW: &str = ". 더 누르지 말고 wait에 code \"phone\"으로 기다렸다가, 돌려받으면 look부터 다시 하세요";
/// 폰에서 멈췄거나 사용자가 폰을 쓴다. 기다리던 단계도 바로 끝낸다.
pub fn paused(e: &str) -> bool { e.contains(PAUSED) || lent(e) }
pub fn lent(e: &str) -> bool { e.contains(LENT) }
/// 돌려받기를 기다리는 동안 물어보는 간격. 오래 쓰면 뜸하게 묻는다
const ASK: Duration = Duration::from_secs(3);
const ASK_SLOW: Duration = Duration::from_secs(10);
const DOWN: &str = "폰이 연결돼 있지 않음. 폰에서 「폰 조작」 앱의 접근성이 켜져 있고 Tailscale이 켜져 있는지 보세요";
/// 끊겼다가 다시 붙는 것을 기다려 주는 시간
const REJOIN: Duration = Duration::from_secs(6);
const MAX_WAIT: u64 = 600;
/// 명령 하나에서 모아 두는 화면의 수와, 누르지 않고 기다리는 동안 남기는 간격
const FRAMES: usize = 150;
const APART: Duration = Duration::from_secs(2);

struct Live { sid: String, keys: Keys, turn: u64, polling: bool, at: Instant, about: Value }

/// 폰에 시킨 일 하나. 답이 올 때까지 같은 번호로 다시 보내므로 끊겨도 잃지 않고, 폰은 같은 번호를 두 번 하지 않는다.
struct Job { id: u64, text: Vec<u8>, sent: bool }

#[derive(Default)]
struct State { live: Option<Live>, coming: Option<Live>, job: Option<Job>, back: Option<(u64, Value, Vec<u8>)>, count: u64, used: Option<Instant>, opened: String, front: String, film: Option<Film> }

/// 일정이 도는 동안 찍은 화면. 누르기 직전에 본 것과 마지막에 본 것은 빠뜨리지 않는다.
/// 앞의 `sure`장은 엔진이 연 앱의 것이 틀림없다. 그 뒤는 찍는 사이 사용자가 다른 앱으로 갔을 수 있어 아직 모른다.
#[derive(Default)]
struct Film { shots: Vec<Shot>, sure: usize }

/// `loose`면 앞의 것과 너무 가까워, 다음 것이 오면 자리를 내준다.
struct Shot { at: Instant, hms: String, jpg: Vec<u8>, loose: bool }

impl Film {
    fn add(&mut self, jpg: &[u8]) {
        if self.shots.last().is_some_and(|s| s.jpg == jpg) { return; }
        self.shots.pop_if(|s| s.loose);
        self.sure = self.sure.min(self.shots.len());
        let loose = self.shots.last().is_some_and(|s| s.at.elapsed() < APART);
        if self.shots.len() == FRAMES { self.shots.remove(0); self.sure = self.sure.saturating_sub(1); }
        self.shots.push(Shot { at: Instant::now(), hms: crate::clock::hms(), jpg: jpg.to_vec(), loose });
    }

    /// 마지막 화면을 보고 무엇을 하려 한다. `found`면 그 화면에서 찾은 것을 누르는 것이라 우리 앱의 것이 틀림없다.
    fn act(&mut self, found: bool) {
        if let Some(s) = self.shots.last_mut() { s.loose = false; }
        if found { self.sure = self.shots.len(); }
    }

    /// 앞에 있는 앱을 알았다. 우리 앱이 아니면 그것인지 모르고 찍은 것을 버린다.
    fn front(&mut self, ours: bool) { if ours { self.sure = self.shots.len() } else { self.shots.truncate(self.sure) } }
}

impl State {
    /// 엔진이 연 앱의 화면만 모은다. 사용자가 보던 앱은 남기지 않는다.
    fn frame(&mut self, op: &str, v: &Value, jpg: &[u8]) {
        // 앱이 바뀌는 중에는 이름이 비어 있다
        let pkg = v["pkg"].as_str().filter(|p| !p.is_empty() && matches!(op, "tree" | "state"));
        if op == "tree" || pkg.is_some() { self.front = pkg.unwrap_or("").into(); }
        let ours = !self.front.is_empty() && self.front == self.opened;
        let Some(f) = &mut self.film else { return };
        if pkg.is_some() { f.front(ours); }
        if op == "shot" && ours && v["black"] != true { f.add(jpg); }
    }
}

/// `file`은 등록된 폰의 공개 열쇠.
/// `turn`은 시키는 차례. 폰은 한 번에 하나만 한다.
pub struct Droid { file: PathBuf, m: Mutex<State>, cv: Condvar, turn: Mutex<()> }

/// 앞 네 바이트는 JSON의 길이, JSON 뒤는 그림.
fn split(b: &[u8]) -> Option<(Value, Vec<u8>)> {
    let n = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
    Some((serde_json::from_slice(b.get(4..n.checked_add(4)?)?).ok()?, b[n + 4..].to_vec()))
}

impl Droid {
    pub fn new(file: PathBuf) -> Droid { Droid { file, m: Mutex::default(), cv: Condvar::new(), turn: Mutex::default() } }

    fn lock(&self) -> MutexGuard<'_, State> { self.m.lock().unwrap_or_else(|e| e.into_inner()) }

    pub fn known(&self) -> bool { Phone::load(&self.file).is_some() }

    pub fn up(&self) -> bool { self.lock().live.as_ref().is_some_and(|l| l.polling || l.at.elapsed() < REJOIN) }

    /// 폰이 붙으려 한다. `eph`는 폰이 이번에 만든 공개 열쇠. 맞는 열쇠로 잠근 것이 처음 올 때까지는 앞의 연결을 그대로 둔다.
    pub fn open(&self, key: &str, eph: &str, sig: &str) -> R<String> {
        let phone = Phone::load(&self.file).filter(|p| p.key.eq_ignore_ascii_case(key)).ok_or(NEW)?;
        if !phone.signed_as("pc-droid", eph, sig) { return Err("서명이 맞지 않음".into()); }
        let theirs = unhex(eph).and_then(|k| PublicKey::from_public_key_der(&k).ok()).ok_or("열쇠가 아님")?;
        let (secret, mine) = pair();
        let shared = diffie_hellman(secret.to_nonzero_scalar(), theirs.as_affine());
        let sid = random_hex(16);
        let keys = Keys::new(shared.raw_secret_bytes(), &format!("pc-droid {sid} {mine}"), eph);
        self.lock().coming = Some(Live { sid: sid.clone(), keys, turn: 0, polling: false, at: Instant::now(), about: Value::Null });
        Ok(json!({ "sid": sid, "key": mine }).to_string())
    }

    /// 폰이 앞의 결과를 주고 다음 일을 기다린다.
    pub fn next(&self, sid: &str, n: u64, data: &[u8], wait: u64) -> R<Vec<u8>> {
        let mut s = self.lock();
        if s.coming.as_ref().is_some_and(|l| l.sid == sid) {
            let l = s.coming.as_ref().ok_or(GONE)?;
            let got = l.keys.open(n, data)?;
            s.live = s.coming.take();
            // 폰 앱이 다시 켜졌다면 하던 일을 어디까지 했는지 모른다. 두 번 하지 않게 거기서 끝낸다
            if let Some(j) = s.job.take_if(|j| j.sent) { s.back = Some((j.id, json!({ "ok": false, "error": "하는 중에 폰 앱이 다시 연결됨. 됐는지 look으로 확인하세요" }), vec![])); }
            self.take(&mut s, &got);
        } else {
            let l = s.live.as_ref().filter(|l| l.sid == sid).ok_or(GONE)?;
            let got = l.keys.open(n, data)?;
            self.take(&mut s, &got);
        }
        let end = Instant::now() + Duration::from_secs(wait.min(MAX_WAIT));
        let l = s.live.as_mut().ok_or(GONE)?;
        l.turn += 1;
        l.polling = true;
        let me = l.turn;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let State { live, job, .. } = &mut *s;
            let l = live.as_mut().filter(|l| l.sid == sid).ok_or(GONE)?;
            l.at = Instant::now();
            // 새 요청이 왔으면 이 요청은 폰이 이미 버린 것이다
            if l.turn != me { return Ok(l.keys.seal("job", b"{}")); }
            if let Some(j) = job { j.sent = true; l.polling = false; return Ok(l.keys.seal("job", &j.text)); }
            if left.is_zero() { l.polling = false; return Ok(l.keys.seal("job", b"{}")); }
            s = self.cv.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    fn take(&self, s: &mut State, got: &[u8]) {
        if let Some((mut v, blob)) = split(got) {
            if let (Some(l), false) = (s.live.as_mut(), v["about"].is_null()) { l.about = v["about"].take(); }
            if let Some(id) = v["id"].as_u64() && s.job.as_ref().is_some_and(|j| j.id == id) { s.job = None; s.back = Some((id, v, blob)); }
        }
        self.cv.notify_all();
    }

    /// 폰에 일을 하나 시키고 결과를 받는다.
    pub fn call(&self, op: &str, args: Value, limit: Duration) -> R<(Value, Vec<u8>)> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        self.send(op, args, limit)
    }

    /// 다른 일을 하는 중이면 기다리지 않고 None.
    pub fn try_call(&self, op: &str, args: Value, limit: Duration) -> Option<R<(Value, Vec<u8>)>> {
        let _turn = match self.turn.try_lock() { Ok(t) => t, Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(), Err(_) => return None };
        Some(self.send(op, args, limit))
    }

    fn send(&self, op: &str, mut args: Value, limit: Duration) -> R<(Value, Vec<u8>)> {
        if !self.known() { return Err("조작할 폰이 등록돼 있지 않음".into()); }
        let mut s = self.lock();
        s.count += 1;
        if op != "state" { s.used = Some(Instant::now()); }
        if let Some(f) = s.film.as_mut().filter(|_| matches!(op, "touch" | "act" | "key" | "scroll")) { f.act(matches!(op, "touch" | "act")); }
        let id = s.count;
        args["id"] = json!(id);
        args["op"] = json!(op);
        s.back = None;
        s.job = Some(Job { id, text: args.to_string().into_bytes(), sent: false });
        self.cv.notify_all();
        let t = Instant::now();
        loop {
            if s.back.as_ref().is_some_and(|b| b.0 == id) && let Some((_, mut v, blob)) = s.back.take() {
                if op == "open" && let Some(p) = v["value"]["pkg"].as_str() { s.opened = p.into(); }
                if v["ok"] == true { s.frame(op, &v["value"], &blob); }
                if v["ok"] == true { return Ok((v["value"].take(), blob)); }
                let e = v["error"].as_str().unwrap_or("폰의 답이 이상함");
                return Err(if lent(e) { format!("{e}{LENT_HOW}") } else { e.to_string() });
            }
            let sent = s.job.as_ref().is_some_and(|j| j.sent);
            let left = if sent { limit } else { REJOIN.min(limit) }.saturating_sub(t.elapsed());
            if left.is_zero() {
                s.job = None;
                return Err(if sent { "폰이 답하지 않음. 시킨 것은 됐을 수 있으니 look으로 확인하세요".into() } else { DOWN.to_string() });
            }
            s = self.cv.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// 사용자가 폰을 다 쓸 때까지 기다린다. 앞에 있는 앱이 그대로인지는 모르므로 알려 준다.
    pub fn back(&self, limit: Duration) -> R<String> {
        let (t, mut lost) = (Instant::now(), None);
        loop {
            let why = match self.call("state", json!({}), Duration::from_secs(4)) {
                Ok((v, _)) if v["paused"] == true => return Err(format!("{PAUSED}. 다시 허용하기 전에는 할 수 없음")),
                Ok((v, _)) if v["lent"] != true => return Ok(format!("폰을 쓸 수 있음. 지금 앞에 있는 앱: \"{}\". 화면이 달라졌을 수 있으니 look부터 하세요", v["app"].as_str().unwrap_or(""))),
                Ok(_) => { lost = None; format!("아직 {LENT}. 다시 기다리세요") }
                // 잠깐 끊긴 것은 기다린다
                Err(e) if !self.known() || lost.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(60) => return Err(e),
                Err(e) => e,
            };
            if STOP.load(Ordering::SeqCst) { return Err("엔진이 정지돼 있음".into()); }
            let left = limit.saturating_sub(t.elapsed());
            if left.is_zero() { return Err(why); }
            std::thread::sleep(left.min(if t.elapsed() < Duration::from_secs(300) { ASK } else { ASK_SLOW }));
        }
    }

    /// 마지막으로 폰을 보거나 누른 지 얼마나 됐는지.
    pub fn idle(&self) -> Duration { self.lock().used.map_or(Duration::MAX, |t| t.elapsed()) }

    /// 마지막으로 연 앱.
    pub fn opened(&self) -> String { self.lock().opened.clone() }

    /// 이제부터 찍는 화면을 모은다.
    pub fn film(&self) { self.lock().film = Some(Film::default()); }

    /// 모은 화면과 그것을 찍은 때(083015). 모으기를 끝낸다.
    pub fn reel(&self) -> Vec<(String, Vec<u8>)> {
        // 마지막 것을 찍은 뒤로 앱이 그대로인지 물어본다. 답이 없으면 그것은 버린다
        if self.lock().film.as_ref().is_some_and(|f| f.sure < f.shots.len()) { let _ = self.call("state", json!({}), Duration::from_secs(4)); }
        let Some(mut f) = self.lock().film.take() else { return vec![] };
        f.front(false);
        f.shots.into_iter().map(|s| (s.hms, s.jpg)).collect()
    }

    /// 폰이 붙을 때 알려 준 것 (이름, 앱 버전).
    pub fn about(&self) -> Value { self.lock().live.as_ref().map(|l| l.about.clone()).unwrap_or_default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_split() {
        let m = [&7u32.to_be_bytes()[..], b"{\"a\":1}", b"jpg"].concat();
        assert_eq!(split(&m), Some((json!({ "a": 1 }), b"jpg".to_vec())));
        assert_eq!(split(&[0, 0, 0, 9, b'{']), None);
        assert_eq!(split(&[255; 8]), None);
    }

    fn filming() -> State { State { opened: "bank".into(), film: Some(Film::default()), ..State::default() } }
    fn front(s: &mut State, pkg: &str) { s.frame("tree", &json!({ "pkg": pkg }), b""); }
    fn shot(s: &mut State, jpg: &str) -> String {
        s.frame("shot", &json!({ "black": jpg == "black" }), jpg.as_bytes());
        s.film.iter().flat_map(|f| &f.shots).map(|s| String::from_utf8_lossy(&s.jpg)).collect()
    }

    #[test]
    fn only_our_app_is_filmed() {
        let mut s = filming();
        front(&mut s, "game");
        assert_eq!(shot(&mut s, "x"), "");
        front(&mut s, "bank");
        assert_eq!(shot(&mut s, "black"), "");
        assert_eq!(shot(&mut s, "a"), "a");
        front(&mut s, "bank");
        // 찍는 사이 사용자가 다른 앱으로 갔다
        s.film.as_mut().unwrap().act(false);
        assert_eq!(shot(&mut s, "b"), "ab");
        front(&mut s, "game");
        assert_eq!(shot(&mut s, "x"), "a");
        // 화면에서 찾은 것을 눌러 다른 앱이 떴다. 누르기 전에 본 것은 남는다
        front(&mut s, "bank");
        shot(&mut s, "c");
        s.film.as_mut().unwrap().act(true);
        front(&mut s, "");
        front(&mut s, "shop");
        assert_eq!(shot(&mut s, "x"), "ac");
        s.film = None;
        front(&mut s, "bank");
        assert_eq!(shot(&mut s, "d"), "");
    }

    #[test]
    fn what_was_acted_on_and_the_last_are_kept() {
        let mut s = filming();
        front(&mut s, "bank");
        assert_eq!(shot(&mut s, "a"), "a");
        assert_eq!(shot(&mut s, "a"), "a", "그대로인 화면은 하나만");
        assert_eq!(shot(&mut s, "b"), "ab");
        assert_eq!(shot(&mut s, "c"), "ac", "잇달아 찍은 것은 마지막 것만");
        s.film.as_mut().unwrap().act(true);
        assert_eq!(shot(&mut s, "d"), "acd", "보고 누른 것은 잇달아 찍었어도 남긴다");
        for _ in 0..FRAMES { let f = s.film.as_mut().unwrap(); f.act(true); f.add(format!("{:?}", Instant::now()).as_bytes()); }
        let f = s.film.as_ref().unwrap();
        assert!(f.shots.len() <= FRAMES && f.sure <= f.shots.len() && f.shots[0].jpg != b"a", "넘치면 오래된 것부터 버린다");
    }

    #[test]
    fn unknown_phones_are_refused() {
        let d = Droid::new("없는 파일".into());
        assert_eq!(d.open("00", "00", "00"), Err(NEW.into()));
        assert!(d.next("a", 1, &[], 0).is_err() && !d.up());
        assert!(d.call("tree", json!({}), Duration::from_secs(1)).unwrap_err().contains("등록"));
    }
}

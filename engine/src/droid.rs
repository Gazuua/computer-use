//! 조작할 안드로이드 폰과의 연결. 폰 앱(phone/ctl)이 요청을 하나 걸어 두면 그 답에 일을 실어 보내고, 폰은 다음 요청에 결과를 싣는다.
//! 등록한 열쇠로 서명한 폰만 붙는다. 오가는 것은 붙을 때 나눈 일회용 열쇠로 잠그므로 중계는 내용을 모른다.
use crate::hand::{Keys, pair};
use crate::phone::{Phone, random_hex, unhex};
use p256::ecdh::diffie_hellman;
use p256::pkcs8::DecodePublicKey;
use p256::PublicKey;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

type R<T> = Result<T, String>;

pub const GONE: &str = "연결이 바뀜";
pub const NEW: &str = "등록 전";
/// 폰 앱이 하는 말. 사용자가 다시 허용할 때까지는 무엇을 시켜도 이 답이다
const PAUSED: &str = "사용자가 폰에서 멈춤";
pub fn paused(e: &str) -> bool { e.contains(PAUSED) }
const DOWN: &str = "폰이 연결돼 있지 않음. 폰에서 「폰 조작」 앱의 접근성이 켜져 있고 Tailscale이 켜져 있는지 보세요";
/// 끊겼다가 다시 붙는 것을 기다려 주는 시간
const REJOIN: Duration = Duration::from_secs(6);
const MAX_WAIT: u64 = 600;
/// 모아 두는 화면의 수와, 그 사이의 시간. 헤맨 곳은 막힌 순간보다 몇 초 앞이다
const FRAMES: usize = 8;
const APART: Duration = Duration::from_secs(2);

struct Live { sid: String, keys: Keys, turn: u64, polling: bool, at: Instant, about: Value }

/// 폰에 시킨 일 하나. 답이 올 때까지 같은 번호로 다시 보내므로 끊겨도 잃지 않고, 폰은 같은 번호를 두 번 하지 않는다.
struct Job { id: u64, text: Vec<u8>, sent: bool }

#[derive(Default)]
struct State { live: Option<Live>, coming: Option<Live>, job: Option<Job>, back: Option<(u64, Value, Vec<u8>)>, count: u64, used: Option<Instant>, opened: String, front: String, film: Option<VecDeque<(Instant, Vec<u8>)>> }

impl State {
    /// 엔진이 연 앱의 화면만 모은다. 사용자가 보던 앱은 남기지 않는다.
    fn frame(&mut self, op: &str, v: &Value, jpg: &[u8]) {
        if op == "tree" { self.front = v["pkg"].as_str().unwrap_or("").into(); }
        if op != "shot" || v["black"] == true || self.front.is_empty() || self.front != self.opened { return; }
        let Some(f) = self.film.as_mut().filter(|f| f.back().is_none_or(|(t, _)| t.elapsed() >= APART)) else { return };
        if f.len() == FRAMES { f.pop_front(); }
        f.push_back((Instant::now(), jpg.to_vec()));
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
                return if v["ok"] == true { Ok((v["value"].take(), blob)) } else { Err(v["error"].as_str().unwrap_or("폰의 답이 이상함").to_string()) };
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

    /// 마지막으로 폰을 보거나 누른 지 얼마나 됐는지.
    pub fn idle(&self) -> Duration { self.lock().used.map_or(Duration::MAX, |t| t.elapsed()) }

    /// 마지막으로 연 앱.
    pub fn opened(&self) -> String { self.lock().opened.clone() }

    /// 이제부터 찍는 화면을 몇 장 모은다.
    pub fn film(&self) { self.lock().film = Some(VecDeque::new()); }

    /// 모은 화면과 그것이 얼마나 앞의 것인지. 모으기를 끝낸다.
    pub fn reel(&self) -> Vec<(Duration, Vec<u8>)> { self.lock().film.take().into_iter().flatten().map(|(t, jpg)| (t.elapsed(), jpg)).collect() }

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

    #[test]
    fn only_our_app_is_filmed() {
        let mut s = State { opened: "bank".into(), film: Some(VecDeque::new()), ..State::default() };
        let shot = |s: &mut State, pkg: &str, black: bool| { s.frame("tree", &json!({ "pkg": pkg }), b""); s.frame("shot", &json!({ "black": black }), b"jpg"); s.film.as_ref().map_or(0, |f| f.len()) };
        assert_eq!(shot(&mut s, "game", false), 0);
        assert_eq!(shot(&mut s, "bank", true), 0);
        assert_eq!(shot(&mut s, "bank", false), 1);
        assert_eq!(shot(&mut s, "bank", false), 1, "잇달아 찍은 것은 하나만");
        s.film = None;
        assert_eq!(shot(&mut s, "bank", false), 0);
    }

    #[test]
    fn unknown_phones_are_refused() {
        let d = Droid::new("없는 파일".into());
        assert_eq!(d.open("00", "00", "00"), Err(NEW.into()));
        assert!(d.next("a", 1, &[], 0).is_err() && !d.up());
        assert!(d.call("tree", json!({}), Duration::from_secs(1)).unwrap_err().contains("등록"));
    }
}

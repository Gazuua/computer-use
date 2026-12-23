//! 승인을 기다리는 일 하나와 끝난 일들. 폰 앱(중계)과 `pc wait`가 여기를 본다.
use crate::proto::Response;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const KEEP: usize = 30;

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// 폰에 보여 주고 서명받는 것. `body`의 글자 하나까지 그대로 서명한다. `until`이 0이면 시간 제한이 없다.
#[derive(Clone, Debug)]
pub struct Card { pub code: String, pub what: String, pub place: String, pub body: String, pub until: u64 }

struct Done { card: Card, end: String, ok: bool, at: u64, reply: Response }

/// `hand`는 사용자가 폰에서 직접 할 일, `live`는 지금 하고 있는 것의 번호
struct Board { rev: u64, open: Option<Card>, hand: Option<Card>, live: String, busy: String, done: VecDeque<Done>, seen: Option<Instant> }

pub struct Desk { m: Mutex<Board>, cv: Condvar }

impl Default for Desk { fn default() -> Self { Desk::new() } }

impl Desk {
    pub fn new() -> Desk {
        // 시각에서 시작하면 엔진을 다시 켜도 폰이 기억하는 번호보다 크다
        Desk { m: Mutex::new(Board { rev: now_ms(), open: None, hand: None, live: String::new(), busy: String::new(), done: VecDeque::new(), seen: None }), cv: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, Board> {
        let mut b = self.m.lock().unwrap_or_else(|e| e.into_inner());
        if b.open.as_ref().is_some_and(|c| c.until != 0 && c.until <= now_ms()) {
            let c = b.open.take().unwrap();
            Self::finish(&mut b, c, "만료", false, "시간이 지나 승인이 만료됨".into());
            self.cv.notify_all();
        }
        b
    }

    fn finish(b: &mut Board, card: Card, end: &str, ok: bool, text: String) {
        b.done.push_front(Done { card, end: end.into(), ok, at: now_ms(), reply: Response { ok, text, bytes: 0 } });
        b.done.truncate(KEEP);
        b.rev += 1;
    }

    pub fn open(&self, card: Card) {
        let mut b = self.lock();
        if let Some(old) = b.open.take() { Self::finish(&mut b, old, "취소", false, "다른 조작을 해서 취소됨".into()); }
        b.open = Some(card);
        b.rev += 1;
        self.cv.notify_all();
    }

    /// 기다리던 일을 끝낸다. 이미 끝났거나 만료됐으면 None.
    pub fn take(&self, code: &str) -> Option<Card> {
        let mut b = self.lock();
        if b.open.as_ref().is_none_or(|c| c.code != code) { return None; }
        b.rev += 1;
        b.busy = code.into();
        self.cv.notify_all();
        b.open.take()
    }

    pub fn done(&self, card: Card, end: &str, ok: bool, text: String) {
        let mut b = self.lock();
        b.busy.clear();
        Self::finish(&mut b, card, end, ok, text);
        drop(b);
        self.cv.notify_all();
    }

    /// 사용자가 폰에서 직접 할 일을 올린다.
    pub fn offer(&self, card: Card) {
        let mut b = self.lock();
        if let Some(old) = b.hand.take() { Self::finish(&mut b, old, "취소", false, "다른 일로 바뀜".into()); }
        b.hand = Some(card);
        b.rev += 1;
        self.cv.notify_all();
    }

    /// 아직 시작하지 않은 것을 내린다.
    pub fn withdraw(&self, code: &str, end: &str, ok: bool, text: String) -> bool {
        let mut b = self.lock();
        if b.hand.as_ref().is_none_or(|c| c.code != code) { return false; }
        let c = b.hand.take().unwrap();
        Self::finish(&mut b, c, end, ok, text);
        self.cv.notify_all();
        true
    }

    /// 사용자가 원격 화면에서 하기 시작했다.
    pub fn live(&self, code: &str) {
        let mut b = self.lock();
        if b.hand.as_ref().is_some_and(|c| c.code == code) { b.hand = None; }
        b.live = code.into();
        b.rev += 1;
        self.cv.notify_all();
    }

    pub fn close(&self, card: Card, end: &str, ok: bool, text: String) {
        let mut b = self.lock();
        if b.live == card.code { b.live.clear(); }
        Self::finish(&mut b, card, end, ok, text);
        self.cv.notify_all();
    }

    /// 지금 기다리는 일. `since`와 달라질 때까지 기다린다.
    pub fn next(&self, since: u64) -> (u64, Option<Card>) {
        let mut b = self.lock();
        while b.rev == since {
            drop(self.cv.wait_timeout(b, Duration::from_secs(5)).unwrap_or_else(|e| e.into_inner()));
            b = self.lock();
        }
        (b.rev, b.open.clone())
    }

    pub fn waiting(&self, code: &str) -> bool {
        self.lock().open.as_ref().is_some_and(|c| c.code == code)
    }

    pub fn phone_near(&self) -> bool {
        self.lock().seen.is_some_and(|t| t.elapsed() < Duration::from_secs(40))
    }

    /// 폰에 보낼 상태. `since`와 달라질 때까지 기다린다. 화면 내용은 넣지 않는다.
    pub fn board(&self, since: u64, wait: Duration) -> serde_json::Value {
        let end = Instant::now() + wait;
        let mut b = self.lock();
        loop {
            b.seen = Some(Instant::now());
            let left = end.saturating_duration_since(Instant::now());
            if b.rev != since || left.is_zero() { break; }
            let expire = b.open.as_ref().filter(|c| c.until != 0).map(|c| Duration::from_millis(c.until.saturating_sub(now_ms()) + 5)).unwrap_or(left);
            drop(self.cv.wait_timeout(b, left.min(expire)).unwrap_or_else(|e| e.into_inner()));
            b = self.lock();
        }
        let card = |c: &Option<Card>| c.as_ref().map(|c| serde_json::json!({ "code": c.code, "body": c.body, "until": c.until }));
        serde_json::json!({
            "rev": b.rev,
            "open": card(&b.open),
            "hand": card(&b.hand),
            "live": b.live,
            "recent": b.done.iter().map(|d| serde_json::json!({
                "code": d.card.code, "what": d.card.what, "place": d.card.place, "end": d.end, "ok": d.ok, "at": d.at,
            })).collect::<Vec<_>>(),
        })
    }

    /// 그 번호의 일이 끝날 때까지 기다렸다가 결과를 준다.
    pub fn wait(&self, code: &str, limit: Duration) -> Response {
        let end = Instant::now() + limit;
        let mut b = self.lock();
        let mut known = false;
        loop {
            if let Some(d) = b.done.iter().find(|d| d.card.code == code) { return d.reply.clone(); }
            known |= b.busy == code || b.live == code || b.hand.as_ref().is_some_and(|c| c.code == code) || b.open.as_ref().is_some_and(|c| c.code == code);
            let left = end.saturating_duration_since(Instant::now());
            let no = |t: &str| Response { ok: false, text: t.into(), bytes: 0 };
            if !known { return no("그 번호로 기다리는 동작이 없음"); }
            if left.is_zero() { return no("아직 끝나지 않음"); }
            drop(self.cv.wait_timeout(b, left.min(Duration::from_secs(1))).unwrap_or_else(|e| e.into_inner()));
            b = self.lock();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn card(code: &str, ms: u64) -> Card {
        Card { code: code.into(), what: "결제".into(), place: "시험".into(), body: "{}".into(), until: now_ms() + ms }
    }

    #[test]
    fn waits_until_done() {
        let d = Arc::new(Desk::new());
        d.open(card("aaaa", 60_000));
        let (d2, t) = (d.clone(), Instant::now());
        let h = std::thread::spawn(move || d2.wait("aaaa", Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(60));
        let c = d.take("aaaa").unwrap();
        assert!(d.take("aaaa").is_none(), "한 번만");
        d.done(c, "승인", true, "됨".into());
        let r = h.join().unwrap();
        assert!(r.ok && r.text == "됨" && t.elapsed() < Duration::from_secs(2));
        assert!(!d.wait("없음", Duration::from_secs(5)).ok);
    }

    #[test]
    fn board_wakes_on_change_and_expiry() {
        let d = Desk::new();
        let rev = d.board(0, Duration::ZERO)["rev"].as_u64().unwrap();
        d.open(card("bbbb", 80));
        let b = d.board(rev, Duration::from_secs(5));
        assert_eq!(b["open"]["code"], "bbbb");
        let t = Instant::now();
        let b = d.board(b["rev"].as_u64().unwrap(), Duration::from_secs(5));
        assert!(t.elapsed() < Duration::from_secs(1));
        assert!(b["open"].is_null() && b["recent"][0]["end"] == "만료");
        assert!(d.take("bbbb").is_none());
    }

    #[test]
    fn zero_means_no_limit() {
        let d = Desk::new();
        d.open(Card { until: 0, ..card("eeee", 0) });
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(d.board(0, Duration::ZERO)["open"]["code"], "eeee");
        assert!(d.take("eeee").is_some());
    }

    #[test]
    fn a_new_card_cancels_the_old() {
        let d = Desk::new();
        d.open(card("cccc", 60_000));
        d.open(card("dddd", 60_000));
        assert!(d.take("cccc").is_none());
        assert!(d.wait("cccc", Duration::ZERO).text.contains("취소"));
    }
}

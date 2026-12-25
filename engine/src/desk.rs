//! 승인을 기다리는 일(PC와 폰에 하나씩)과 끝난 일들. 폰 앱(중계)과 `pc wait`가 여기를 본다.
use crate::lane::Lane;
use crate::phone::random_hex;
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
pub struct Card { pub lane: Lane, pub code: String, pub what: String, pub place: String, pub body: String, pub until: u64 }

pub fn new_code() -> String {
    let mut n = u64::from_str_radix(&random_hex(8), 16).unwrap_or(0) as usize;
    let set = b"abcdefghjkmnpqrstuvwxyz23456789";
    (0..4).map(|_| { let c = set[n % set.len()] as char; n /= set.len(); c }).collect()
}

impl Card {
    /// 승인을 물을 것. 한 번 쓴 서명을 다시 쓸 수 없게 매번 다른 값을 넣는다.
    pub fn new(lane: Lane, what: &str, place: &str, facts: &[String], until: u64) -> Card {
        let code = new_code();
        let body = serde_json::json!({ "code": code, "nonce": random_hex(16), "what": what, "place": place, "facts": facts, "until": until }).to_string();
        Card { lane, code, what: what.into(), place: place.into(), body, until }
    }
}

/// `news`는 폰에 알림으로도 띄울 것
struct Done { card: Card, end: String, ok: bool, at: u64, reply: Response, news: bool }

/// `hand`는 사용자가 폰에서 직접 할 일, `live`는 지금 하고 있는 것의 번호
/// `app`은 폰에 깔린 승인 앱의 버전 번호(모르면 0), `get`은 폰이 받을 앱과 시킨 때
/// `open`은 먼저 온 것부터, 올린 때의 `rev`와 함께. `busy`는 승인받아 하는 중인 것들
/// `said`는 일정이 물은 것에 온 답. 시계가 가져간다
struct Board { said: Vec<(String, bool)>, rev: u64, open: Vec<(u64, Card)>, hand: Option<Card>, live: String, busy: Vec<String>, done: VecDeque<Done>, seen: Option<Instant>, app: u64, get: Option<(String, u64)> }

pub struct Desk { m: Mutex<Board>, cv: Condvar }

impl Default for Desk { fn default() -> Self { Desk::new() } }

impl Desk {
    pub fn new() -> Desk {
        // 시각에서 시작하면 엔진을 다시 켜도 폰이 기억하는 번호보다 크다
        Desk { m: Mutex::new(Board { said: vec![], rev: now_ms(), open: vec![], hand: None, live: String::new(), busy: vec![], done: VecDeque::new(), seen: None, app: 0, get: None }), cv: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, Board> {
        let mut b = self.m.lock().unwrap_or_else(|e| e.into_inner());
        while let Some(i) = b.open.iter().position(|(_, c)| c.until != 0 && c.until <= now_ms()) {
            let (_, c) = b.open.remove(i);
            Self::finish(&mut b, c, "만료", false, "시간이 지나 승인이 만료됨".into());
            self.cv.notify_all();
        }
        b
    }

    fn finish(b: &mut Board, card: Card, end: &str, ok: bool, text: String) {
        b.done.push_front(Done { card, end: end.into(), ok, at: now_ms(), reply: Response { ok, text, bytes: 0 }, news: false });
        b.done.truncate(KEEP);
        b.rev += 1;
    }

    pub fn open(&self, card: Card) {
        let mut b = self.lock();
        // 같은 곳에서 기다리던 것은 못 하게 된다. 일정끼리는 상관없다
        if let Some(i) = b.open.iter().position(|(_, c)| c.lane == card.lane && card.lane != Lane::Clock) { let (_, old) = b.open.remove(i); Self::finish(&mut b, old, "취소", false, "다른 조작을 해서 취소됨".into()); }
        b.rev += 1;
        let rev = b.rev;
        b.open.push((rev, card));
        self.cv.notify_all();
    }

    /// 기다리던 일을 끝낸다. 이미 끝났거나 만료됐으면 None.
    pub fn take(&self, code: &str) -> Option<Card> {
        let mut b = self.lock();
        let i = b.open.iter().position(|(_, c)| c.code == code)?;
        b.rev += 1;
        b.busy.push(code.into());
        self.cv.notify_all();
        Some(b.open.remove(i).1)
    }

    pub fn done(&self, card: Card, end: &str, ok: bool, text: String) {
        let mut b = self.lock();
        b.busy.retain(|c| *c != card.code);
        Self::finish(&mut b, card, end, ok, text);
        drop(b);
        self.cv.notify_all();
    }

    /// 일정이 물은 것에 답한다. 시계를 깨운다.
    pub fn answer(&self, code: &str, yes: bool) -> Option<Card> {
        let mut b = self.lock();
        let i = b.open.iter().position(|(_, c)| c.code == code)?;
        let (_, card) = b.open.remove(i);
        Self::finish(&mut b, card.clone(), if yes { "승인" } else { "거절" }, yes, if yes { "시작함" } else { "사용자가 거절함" }.into());
        b.said.push((code.into(), yes));
        self.cv.notify_all();
        Some(card)
    }

    /// 그동안 온 답.
    pub fn said(&self) -> Vec<(String, bool)> { std::mem::take(&mut self.lock().said) }

    /// 쉰다. 답이 오면 바로 깬다.
    pub fn nap(&self, long: Duration) {
        drop(self.cv.wait_timeout_while(self.lock(), long, |b| b.said.is_empty()));
    }

    /// 스스로 한 일의 결과를 폰에 알린다. 기록에도 남는다.
    pub fn tell(&self, what: &str, text: &str, ok: bool) {
        let mut b = self.lock();
        let card = Card { lane: Lane::Pc, code: String::new(), what: what.into(), place: text.into(), body: String::new(), until: 0 };
        Self::finish(&mut b, card, if ok { "완료" } else { "다시 확인" }, ok, text.into());
        if let Some(d) = b.done.front_mut() { d.news = true; }
        drop(b);
        self.cv.notify_all();
    }

    pub fn set_app(&self, code: u64) { self.lock().app = code; }

    /// 폰에게 새 버전을 받게 한다.
    pub fn fetch(&self, what: &str) -> Result<String, String> {
        if !matches!(what, "app" | "ctl") { return Err(format!("app이나 ctl이어야 함: {what}")); }
        let (code, name) = crate::phone_app(what).ok_or("올려 둔 앱이 없음. tools/apk.mjs로 먼저 만드세요")?;
        if !self.phone_near() { return Err("폰이 연결돼 있지 않음".into()); }
        let mut b = self.lock();
        if b.app == 0 { return Err("폰의 승인 앱이 이것을 모르는 버전임. 앱 설정의 「버전 → 받기」로 한 번 받아야 함".into()); }
        if what == "app" && b.app >= code { return Ok(format!("이미 새 버전 ({name})")); }
        b.get = Some((what.into(), now_ms()));
        b.rev += 1;
        drop(b);
        self.cv.notify_all();
        Ok(format!("폰에 {name}을 받게 함. 폰의 「새 버전」 알림을 누르면 설치 창이 뜸. 창의 「업데이트」는 사용자가 눌러야 함"))
    }

    /// 그곳에 승인을 기다리는 것이 있는지.
    pub fn asking(&self, lane: Lane) -> bool { self.lock().open.iter().any(|(_, c)| c.lane == lane) }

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

    /// `since` 뒤에 올라온 것. 없으면 올라올 때까지 기다린다.
    pub fn next(&self, since: u64) -> (u64, Card) {
        let mut b = self.lock();
        loop {
            if let Some(n) = b.open.iter().find(|(r, _)| *r > since) { return n.clone(); }
            drop(self.cv.wait_timeout(b, Duration::from_secs(5)).unwrap_or_else(|e| e.into_inner()));
            b = self.lock();
        }
    }

    /// 그 번호를 기다리는 곳.
    pub fn lane(&self, code: &str) -> Option<Lane> { self.lock().open.iter().find(|(_, c)| c.code == code).map(|(_, c)| c.lane) }

    /// 서명받을 글.
    pub fn body(&self, code: &str) -> Option<String> { self.lock().open.iter().find(|(_, c)| c.code == code).map(|(_, c)| c.body.clone()) }

    pub fn waiting(&self, code: &str) -> bool {
        self.lock().open.iter().any(|(_, c)| c.code == code)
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
            let expire = b.open.iter().filter(|(_, c)| c.until != 0).map(|(_, c)| Duration::from_millis(c.until.saturating_sub(now_ms()) + 5)).min().unwrap_or(left);
            drop(self.cv.wait_timeout(b, left.min(expire)).unwrap_or_else(|e| e.into_inner()));
            b = self.lock();
        }
        let card = |c: &Card| serde_json::json!({ "code": c.code, "body": c.body, "until": c.until });
        let opens: Vec<serde_json::Value> = b.open.iter().map(|(_, c)| card(c)).collect();
        serde_json::json!({
            "rev": b.rev,
            // 앱 1.7까지는 하나만 안다
            "open": opens.first(),
            "opens": opens,
            "hand": b.hand.as_ref().map(card),
            "live": b.live,
            "get": b.get.as_ref().map(|(what, at)| serde_json::json!({ "what": what, "at": at })),
            "recent": b.done.iter().map(|d| serde_json::json!({
                "code": d.card.code, "what": d.card.what, "place": d.card.place, "end": d.end, "ok": d.ok, "at": d.at, "news": d.news,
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
            known |= b.busy.iter().any(|c| c == code) || b.live == code || b.hand.as_ref().is_some_and(|c| c.code == code) || b.open.iter().any(|(_, c)| c.code == code);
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
        Card { lane: Lane::Pc, code: code.into(), what: "결제".into(), place: "시험".into(), body: "{}".into(), until: now_ms() + ms }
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
    fn news_wakes_the_phone_and_stays_in_the_record() {
        let d = Desk::new();
        let rev = d.board(0, Duration::ZERO)["rev"].as_u64().unwrap();
        d.open(card("aaaa", 60_000));
        d.tell("아침 일", "3개 됨", true);
        let b = d.board(rev, Duration::from_secs(5));
        assert!(b["recent"][0]["what"] == "아침 일" && b["recent"][0]["place"] == "3개 됨" && b["recent"][0]["news"] == true);
        assert!(b["open"]["code"] == "aaaa" && d.asking(Lane::Pc) && !d.asking(Lane::Phone));
        d.done(d.take("aaaa").unwrap(), "승인", true, "됨".into());
        assert_eq!(d.board(0, Duration::ZERO)["recent"][0]["news"], false);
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

    #[test]
    fn schedules_ask_on_their_own() {
        let d = Arc::new(Desk::new());
        let ask = |n: &str| Card::new(Lane::Clock, n, "매일 08:00", &["날씨".into()], 0);
        let (a, b) = (ask("아침"), ask("저녁"));
        assert!(a.code != b.code && a.body.contains(&a.code) && a.body.contains("날씨"));
        d.open(card("aaaa", 60_000));
        for c in [&a, &b] { d.open(c.clone()); }
        // 서로도, 다른 승인도 취소하지 않는다
        assert!([&a.code, &b.code, "aaaa"].iter().all(|c| d.waiting(c)) && !d.asking(Lane::Phone));
        d.nap(Duration::from_millis(20));
        assert!(d.said().is_empty());
        let (d2, t) = (d.clone(), Instant::now());
        let h = std::thread::spawn(move || { d2.nap(Duration::from_secs(10)); d2.said() });
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(d.answer(&a.code, true).unwrap().what, "아침");
        assert_eq!(h.join().unwrap(), [(a.code.clone(), true)]);
        assert!(t.elapsed() < Duration::from_secs(5) && d.answer(&a.code, true).is_none() && d.waiting(&b.code));
        d.answer(&b.code, false);
        assert!(d.said() == [(b.code.clone(), false)] && d.said().is_empty() && !d.wait(&b.code, Duration::ZERO).ok);
    }

    #[test]
    fn pc_and_phone_wait_side_by_side() {
        let d = Desk::new();
        d.open(card("aaaa", 60_000));
        let (rev, first) = d.next(0);
        d.open(Card { lane: Lane::Phone, ..card("bbbb", 60_000) });
        assert_eq!((first.code.as_str(), d.next(rev).1.code.as_str()), ("aaaa", "bbbb"));
        assert_eq!((d.lane("aaaa"), d.lane("bbbb"), d.lane("cccc")), (Some(Lane::Pc), Some(Lane::Phone), None));
        let b = d.board(0, Duration::ZERO);
        assert!(b["open"]["code"] == "aaaa" && b["opens"][1]["code"] == "bbbb");
        let (a, b) = (d.take("aaaa").unwrap(), d.take("bbbb").unwrap());
        d.done(a, "승인", true, "PC".into());
        // 하나가 끝나도 하는 중인 다른 것은 그대로다
        assert!(d.wait("bbbb", Duration::ZERO).text.contains("아직"));
        d.done(b, "승인", true, "폰".into());
        assert_eq!((d.wait("aaaa", Duration::ZERO).text, d.wait("bbbb", Duration::ZERO).text), ("PC".into(), "폰".into()));
    }
}

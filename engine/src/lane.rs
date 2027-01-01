//! 일을 나눠 맡긴다. PC와 폰은 화면도 입력도 따로라 동시에 하고, 같은 곳의 일은 온 차례대로 하나씩 한다.
//! 「방금 쓰던 곳」은 부른 세션마다 따로 기억한다.
use crate::desk::Desk;
use crate::pick::Pick;
use crate::proto::{Request, Response, Step, Target};
use crate::win::Hwnd;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// `Clock`은 맡기는 곳이 아니라, 일정이 시작해도 되는지 묻는 승인의 자리다.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lane { Pc, Phone, Clock }

/// `from`은 나눈 묶음의 앞에 있던 단계 수. 답에 적는 번호를 잇는다. `first`는 이번 do에서 이쪽이 처음 받는 묶음인지.
pub struct Job { pub who: String, pub req: Request, pub from: usize, pub first: bool, pub back: Sender<Answer> }

pub type Answer = (Response, Vec<u8>);

/// 세션마다 따로 두는 것. 오래 안 쓴 세션 것부터 버린다.
pub struct Each<T>(Vec<(String, T)>);

const SESSIONS: usize = 40;

impl<T> Default for Each<T> { fn default() -> Self { Each(vec![]) } }

impl<T: Default> Each<T> {
    pub fn of(&mut self, who: &str) -> &mut T {
        let v = self.take(who);
        self.put(who, v);
        &mut self.0.last_mut().expect("방금 넣음").1
    }

    pub fn take(&mut self, who: &str) -> T {
        self.0.iter().position(|(w, _)| w == who).map(|i| self.0.remove(i).1).unwrap_or_default()
    }

    pub fn put(&mut self, who: &str, v: T) {
        self.0.retain(|(w, _)| w != who);
        if self.0.len() >= SESSIONS { self.0.remove(0); }
        self.0.push((who.into(), v));
    }
}

/// 단계를 한 곳. 바뀌었을 때만 `in`을 적는다.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place { Tab(u32), Win(Hwnd), Phone }

/// 최근에 해낸 단계들과 마지막으로 한 곳. 명령으로 저장할 때 쓴다. 파일로 남기지 않는다.
#[derive(Default)]
pub struct Recent { pub steps: VecDeque<Step>, pub at: Option<Place> }

/// 한 묶음에 PC와 폰이 섞일 수 있어 두 줄이 함께 적는다.
pub type Recents = Mutex<Each<Recent>>;

/// 폰을 가리키는 말인지: phone, 폰, `phone "카카오톡"`
pub fn is_phone(spec: &str) -> bool {
    let s = spec.trim();
    s.eq_ignore_ascii_case("phone") || s == "폰" || Pick::parse(s).is_some_and(|p| p.is_phone())
}

/// 어디서 할 단계인지. 적혀 있지 않으면 `last`, 그 세션이 방금 쓰던 곳.
fn lane_of(s: &Step, last: Lane) -> Lane { place(s).unwrap_or(last) }

/// 단계에 어디인지 적혀 있으면 그곳.
pub fn place(s: &Step) -> Option<Lane> {
    let of = |on: bool| if on { Lane::Phone } else { Lane::Pc };
    if let Some(w) = s.r#in.as_ref().or(s.focus.as_ref()).or(s.close.as_ref()) { return Some(of(is_phone(w))); }
    // 어디인지 적지 않은 open은 늘 PC다
    if s.open.is_some() { return Some(Lane::Pc); }
    if let Some(v) = &s.repeat { return v.iter().find_map(place); }
    let refs = [&s.click, &s.double, &s.right, &s.hover, &s.drag, &s.scroll].into_iter().flatten().filter_map(|t| match t { Target::Ref(r) => Some(r), Target::At(_) => None });
    for r in refs.chain(&s.set).chain(&s.into) {
        if is_phone(r) { return Some(Lane::Phone); }
        if let Some(p) = Pick::parse(r) { if p.is_element() { continue } return Some(Lane::Pc); }
        // p12는 폰의 요소, e12 · t1 · w1은 PC
        return Some(of(r.starts_with('p')));
    }
    None
}

/// 같은 곳에서 할 단계끼리 묶는다.
fn split(steps: Vec<Step>, last: Lane) -> Vec<(Lane, Vec<Step>)> {
    let mut out: Vec<(Lane, Vec<Step>)> = vec![];
    for s in steps {
        let at = out.last().map_or(last, |g| g.0);
        let lane = lane_of(&s, at);
        match out.last_mut() { Some(g) if g.0 == lane => g.1.push(s), _ => out.push((lane, vec![s])) }
    }
    out
}

pub struct Lanes { pc: Sender<Job>, phone: Sender<Job>, desk: Arc<Desk>, recents: Arc<Recents>, last: Mutex<Each<Option<Lane>>> }

impl Lanes {
    /// 두 줄의 받는 쪽은 부른 쪽이 스레드 하나씩에 맡긴다.
    pub fn new(desk: Arc<Desk>, recents: Arc<Recents>) -> (Lanes, Receiver<Job>, Receiver<Job>) {
        let ((pc, a), (phone, b)) = (channel(), channel());
        (Lanes { pc, phone, desk, recents, last: Mutex::default() }, a, b)
    }

    fn last(&self, who: &str, now: Option<Lane>) -> Lane {
        let mut m = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let v = now.or(m.take(who));
        m.put(who, v);
        v.unwrap_or(Lane::Pc)
    }

    fn send(&self, lane: Lane, who: &str, req: Request, from: usize, first: bool) -> Answer {
        let (back, rx) = channel();
        let _ = match lane { Lane::Phone => &self.phone, Lane::Pc | Lane::Clock => &self.pc }.send(Job { who: who.into(), req, from, first, back });
        rx.recv().unwrap_or_else(|_| (Response { ok: false, text: "엔진 내부 오류".into(), bytes: 0 }, vec![]))
    }

    /// 일을 맡기고 끝날 때까지 기다린다.
    pub fn handle(&self, who: &str, req: Request) -> Answer {
        let lane = match &req {
            Request::Look { window: Some(w), .. } | Request::Shot { window: w, .. } => self.last(who, Some(if is_phone(w) { Lane::Phone } else { Lane::Pc })),
            Request::Tidy { .. } => Lane::Phone,
            Request::Approve { code, .. } | Request::Sign { code, .. } | Request::Deny { code } => self.desk.lane(code).unwrap_or(Lane::Pc),
            _ => Lane::Pc,
        };
        match req {
            Request::Do { steps, brief } => self.steps(who, steps, brief),
            Request::Recent => (Response { ok: true, text: self.recent(who), bytes: 0 }, vec![]),
            req => self.send(lane, who, req, 0, true),
        }
    }

    fn recent(&self, who: &str) -> String {
        let mut m = self.recents.lock().unwrap_or_else(|e| e.into_inner());
        let v: Vec<String> = m.of(who).steps.iter().filter_map(|s| serde_json::to_string(s).ok()).collect();
        if v.is_empty() { "아직 해낸 단계가 없음".into() } else { v.join("\n") }
    }

    fn steps(&self, who: &str, steps: Vec<Step>, brief: bool) -> Answer {
        let (mut from, all) = (0, steps.len());
        let (mut ok, mut text) = (true, vec![]);
        let mut groups = split(steps, self.last(who, None));
        if groups.is_empty() { groups.push((Lane::Pc, vec![])); }
        let mut been = vec![];
        for (lane, steps) in groups {
            self.last(who, Some(lane));
            let first = !been.contains(&lane);
            been.push(lane);
            let n = steps.len();
            let (r, _) = self.send(lane, who, Request::Do { steps, brief }, from, first);
            from += n;
            ok = r.ok;
            let over = !ok || crate::saved::ended(&r.text).is_some();
            text.push(r.text);
            if over {
                // 승인을 받아도 이어서 하는 것은 같은 곳의 단계까지다
                if from < all { text.push(format!("그 뒤 {}의 {}개도 실행하지 않음", if lane == Lane::Pc { "폰" } else { "PC" }, all - from)); }
                break;
            }
        }
        (Response { ok, text: text.join("\n"), bytes: 0 }, vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(s: &str) -> Vec<Step> { serde_json::from_str(s).unwrap() }

    fn plan(s: &str, last: Lane) -> Vec<(Lane, usize)> { split(steps(s), last).into_iter().map(|(l, v)| (l, v.len())).collect() }

    #[test]
    fn steps_go_where_they_belong() {
        use Lane::*;
        assert_eq!(plan(r#"[{"open":"가게","in":"phone"},{"set":"edit \"검색\"","text":"a"},{"wait":5},{"key":"enter"}]"#, Pc), [(Phone, 4)]);
        assert_eq!(plan(r#"[{"click":"e1"},{"type":"a"},{"click":"p2"},{"type":"b"},{"open":"notepad"}]"#, Phone), [(Pc, 2), (Phone, 2), (Pc, 1)]);
        assert_eq!(plan(r#"[{"type":"a"}]"#, Pc), [(Pc, 1)]);
        assert_eq!(plan(r#"[{"type":"a"}]"#, Phone), [(Phone, 1)]);
        assert_eq!(plan(r#"[{"scroll":"phone"},{"scroll":"t1"},{"type":"a","into":"p3"},{"click":[1,2],"in":"w1"}]"#, Pc), [(Phone, 1), (Pc, 1), (Phone, 1), (Pc, 1)]);
        assert_eq!(plan(r#"[{"repeat":[{"wait":1},{"click":"button \"a\"","in":"phone"}]},{"repeat":[{"wait":1}]},{"repeat":[{"click":"e1"}]}]"#, Pc), [(Phone, 2), (Pc, 1)]);
        assert!(plan("[]", Pc).is_empty());
    }

    #[test]
    fn phone_words() {
        for s in ["phone", "폰", "phone \"카카오톡\"", "phone \"*\" = \"com.a.b\""] { assert!(is_phone(s), "{s}"); }
        for s in ["w1", "t1", "p1", "chrome \"phone\"", "phonebook"] { assert!(!is_phone(s), "{s}"); }
    }

    #[test]
    fn each_session_has_its_own() {
        let mut e: Each<u32> = Each::default();
        e.put("a", 1);
        e.put("b", 2);
        e.put("a", 3);
        *e.of("b") += 5;
        assert_eq!((e.take("a"), e.take("a"), e.take("b")), (3, 0, 7));
        for i in 0..100 { e.put(&i.to_string(), i); }
        assert_eq!((e.0.len(), e.take("0"), e.take("99")), (SESSIONS, 0, 99));
    }

    /// 한쪽이 오래 걸려도 다른 쪽은 기다리지 않는다. 같은 쪽은 차례를 지킨다.
    #[test]
    fn pc_and_phone_do_not_wait_for_each_other() {
        use std::time::{Duration, Instant};
        let (l, a, b) = Lanes::new(Arc::new(Desk::new()), Arc::default());
        for (rx, ms) in [(a, 300), (b, 10)] {
            std::thread::spawn(move || for j in rx { std::thread::sleep(Duration::from_millis(ms)); let _ = j.back.send((Response { ok: true, text: format!("{ms}:{}", j.from), bytes: 0 }, vec![])); });
        }
        let l = Arc::new(l);
        let slow = { let l = l.clone(); std::thread::spawn(move || l.handle("a", Request::Do { steps: steps(r#"[{"click":"e1"}]"#), brief: false })) };
        std::thread::sleep(Duration::from_millis(30));
        let t = Instant::now();
        assert_eq!(l.handle("b", Request::Do { steps: steps(r#"[{"click":"p1"}]"#), brief: false }).0.text, "10:0");
        assert!(t.elapsed() < Duration::from_millis(200));
        assert_eq!(slow.join().unwrap().0.text, "300:0");
        // a는 PC를, b는 폰을 쓰던 중이다
        assert_eq!(l.handle("b", Request::Do { steps: steps(r#"[{"type":"x"}]"#), brief: false }).0.text, "10:0");
        assert_eq!(l.handle("a", Request::Do { steps: steps(r#"[{"type":"x"},{"click":"p1"}]"#), brief: false }).0.text, "300:0\n10:1");
    }

    /// PC에서 `stop`으로 끝나면 폰의 단계도 하지 않는다.
    #[test]
    fn stop_ends_the_other_place_too() {
        let (l, a, _b) = Lanes::new(Arc::new(Desk::new()), Arc::default());
        std::thread::spawn(move || for j in a { let _ = j.back.send((Response { ok: true, text: "1 stop 끝냄: 쉬는 날".into(), bytes: 0 }, vec![])); });
        let r = l.handle("a", Request::Do { steps: steps(r#"[{"stop":"쉬는 날","if":"text \"a\""},{"click":"p1"}]"#), brief: false }).0;
        assert_eq!((r.ok, r.text.as_str()), (true, "1 stop 끝냄: 쉬는 날\n그 뒤 폰의 1개도 실행하지 않음"));
    }
}

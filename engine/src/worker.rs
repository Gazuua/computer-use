//! 요청을 순서대로 처리한다. PC와 폰에 하나씩 있고, 저마다 한 번에 하나만 한다.
mod behind;
mod droid;
mod hand;
mod photo;
mod replay;
mod rounds;
mod tidy;
mod web;

use crate::chrome::Link;
use crate::desk::{Card, Desk, now_ms};
use crate::droid::Droid;
use crate::hand::Hand;
use crate::input;
use crate::lane::{Each, Job, Lane, Recents, is_phone};
use crate::phone::{Phone, random_hex};
use crate::pick::Pick;
use crate::policy::{Gate, Policy, wipes_disk};
use crate::proto::{Request, Response, Step, Target};
use crate::uia::{El, Uia, squeeze};
use crate::win::{self, Hwnd, Win};
use photo::View;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// 긴급 정지. 단축키로만 풀린다.
pub static STOP: AtomicBool = AtomicBool::new(false);

const LOOK_LINES: usize = 300;
const DIFF_LINES: usize = 60;
const TERM_LINES: usize = 400;

type R<T> = Result<T, String>;

/// 두 줄이 함께 쓰는 것.
#[derive(Clone)]
pub struct Shared {
    pub pol: Policy,
    pub log: PathBuf,
    /// 등록된 폰의 공개 열쇠 파일
    pub phone: PathBuf,
    pub desk: Arc<Desk>,
    pub link: Arc<Link>,
    pub hand: Arc<Hand>,
    /// 조작할 폰
    pub droid: Arc<Droid>,
    pub recents: Arc<Recents>,
}

/// 세션마다 따로 기억하는 것: 지금 다루는 곳과 마지막으로 보여 준 화면.
#[derive(Default)]
struct Mine {
    cur: Option<Hwnd>,
    /// 뒤에서 고른 글 칸. 다음에 칠 글과 키가 들어간다
    aim: Option<El>,
    seen: HashMap<Hwnd, HashMap<u32, String>>,
    /// 터미널에서 마지막으로 읽은 화면
    terms: HashMap<u32, Vec<String>>,
    scale: HashMap<Hwnd, f64>,
    /// 이번 do를 시작할 때 있던 창들
    before: HashSet<Hwnd>,
    /// 마지막으로 사진에서 읽어 보여 준 창과 그 안의 것
    photo: (Hwnd, Vec<(u32, droid::Item)>),
    web: web::Mine,
    mob: droid::Mine,
}

pub struct Worker {
    lane: Lane,
    pol: Policy,
    desk: Arc<Desk>,
    link: Arc<Link>,
    hand: Arc<Hand>,
    web: web::Web,
    link_phone: Arc<Droid>,
    mob: droid::Mob,
    phone: PathBuf,
    /// PC 쪽에만 있다. 두 스레드가 한꺼번에 만들면 실패할 때가 있다
    uia: Option<Uia>,
    log: PathBuf,
    recents: Arc<Recents>,
    /// 지금 시키는 세션과 그 세션의 것
    who: String,
    me: Mine,
    others: Each<Mine>,
    wins: HashMap<u32, (Hwnd, u32)>,
    refs: HashMap<(Hwnd, Vec<i32>), u32>,
    next_ref: u32,
    els: HashMap<u32, El>,
    /// 사진에서 읽은 것과 그 창
    pics: HashMap<u32, (Hwnd, droid::Item)>,
    pic_refs: HashMap<(Hwnd, u64), u32>,
    taken: Vec<photo::Taken>,
    /// 방금 이름을 붙인 것을 다음에 가리킬 줄
    named: Option<String>,
    /// 마지막 Enter 뒤로 그 창에 친 글. 누가 쳤든 Enter를 치면 함께 나간다
    typed: (Hwnd, String),
    front: Option<behind::Front>,
    cursor: (i32, i32),
    /// 이 단계가 가리키는 것이 나타나기를 기다릴 시간
    patience: Option<Duration>,
    /// 이번에 시킨 일의 첫 단계. 화면이 바뀔 까닭이 없으니 없는 것을 오래 찾지 않는다
    opening: bool,
    /// 찾는 동안 이 가운데 하나가 보이면 이 단계는 건너뛴다
    skip: Vec<Pick>,
    /// 방금 멈춘 동작에 필요한 승인
    wanted: Option<Consent>,
    /// 승인을 기다리는 단계들
    pending: Option<Pending>,
    /// 받은 승인. 한 번 쓰면 없어진다
    granted: Option<Consent>,
}

/// 무엇을 승인받는지. 화면에 있던 금액과 받는 사람까지 같아야 같은 승인으로 본다.
#[derive(Clone, PartialEq)]
struct Consent { what: String, place: String, facts: Vec<String> }

/// `who`는 이 일을 시킨 세션. 승인은 다른 곳(폰, PC 화면)에서 올 수 있다.
struct Pending { card: Card, need: Consent, steps: Vec<Step>, who: String }

/// 승인 화면에 보여 줄 줄 수. 넘치면 몇 개가 더 있는지 적는다.
const FACTS: usize = 30;

/// 그 자리를 품은, 이름이 있는 가장 작은 요소.
fn top(els: Vec<(u32, El)>, x: i32, y: i32) -> Option<El> {
    els.into_iter().map(|(_, e)| e)
        .filter(|e| e.useful(false) && !e.name.is_empty() && x >= e.rect.left && x < e.rect.right && y >= e.rect.top && y < e.rect.bottom)
        .min_by_key(|e| (e.rect.right - e.rect.left) as i64 * (e.rect.bottom - e.rect.top) as i64)
}

/// 금액, 그리고 누구에게·무엇을 사는지 적힌 줄만 고른다. 이름표만 있는 줄은 다음 줄과 잇는다.
fn facts(lines: &[String]) -> Vec<String> {
    const LABEL: [&str; 9] = ["받는", "받으실", "예금주", "수취인", "입금", "수수료", "계좌", "상품명", "주문상품"];
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < lines.len() {
        let l = &lines[i];
        let label = LABEL.iter().any(|w| l.contains(w));
        let bare = label && l.chars().count() <= 12 && !l.contains(": ") && !l.chars().any(|c| c.is_ascii_digit());
        let count = l.contains("수량") && l.chars().any(|c| c.is_ascii_digit()) && l.chars().count() <= 30;
        let line = match lines.get(i + 1) {
            _ if count && i > 0 && !is_money(&lines[i - 1]) => format!("상품: {} ({l})", lines[i - 1]),
            Some(next) if bare => { i += 1; format!("{l}: {next}") }
            // 표처럼 금액만 따로 있으면 앞의 이름표와 잇는다
            _ if is_amount(l) && i > 0 && is_label(&lines[i - 1]) => format!("{}: {l}", lines[i - 1]),
            _ if label || is_money(l) => l.clone(),
            _ => { i += 1; continue }
        };
        if !out.contains(&line) { out.push(line); }
        i += 1;
    }
    // 폰에서 먼저 보여야 하는 것: 무엇을·누구에게, 모두 얼마
    let first = |l: &String| if ["상품: ", "받는", "받으실", "예금주", "수취인"].iter().any(|w| l.starts_with(w)) { 0 } else if ["총 결제", "최종 결제", "결제 금액", "결제금액", "합계"].iter().any(|w| l.contains(w)) && is_money(l) { 1 } else { 2 };
    out.sort_by_key(first);
    out
}

fn is_money(line: &str) -> bool {
    line.chars().any(|c| c.is_ascii_digit()) && ["원", "₩", "$", "KRW", "USD"].iter().any(|m| line.contains(m))
}

/// "12,900원"처럼 금액뿐인 줄.
fn is_amount(line: &str) -> bool {
    is_money(line) && line.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || "원₩$,.+-−KRWUSD".contains(c))
}

fn is_label(line: &str) -> bool {
    line.chars().count() <= 16 && !line.contains(':') && !line.chars().any(|c| c.is_ascii_digit())
}

fn new_code() -> String {
    let mut n = u64::from_str_radix(&random_hex(8), 16).unwrap_or(0) as usize;
    let set = b"abcdefghjkmnpqrstuvwxyz23456789";
    (0..4).map(|_| { let c = set[n % set.len()] as char; n /= set.len(); c }).collect()
}

enum Spot { El(Box<El>), At(Hwnd, i32, i32), Pic(Hwnd, Box<droid::Item>) }

fn sleep(ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }

fn halted() -> R<()> {
    if STOP.load(Ordering::SeqCst) { Err("정지 상태. 사용자가 정지 단축키를 다시 눌러야 풀림".into()) } else { Ok(()) }
}

fn is_enter(combo: &str) -> bool { combo.ends_with("enter") || combo.ends_with("return") || matches!(combo, "ctrl+m" | "ctrl+j") }

fn exe(w: Hwnd) -> String {
    win::processes().remove(&win::pid_of(w)).unwrap_or_default()
}

/// 칸에 들어간 글이 친 글과 같은지. 전화번호처럼 칸이 기호를 덧붙이는 것은 봐준다.
fn check_typed(typed: &str, now: &str) -> R<()> {
    let tight = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let (t, n) = (tight(typed), tight(now));
    let numeric = t.chars().all(|c| c.is_ascii_digit() || c.is_ascii_punctuation());
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    if n.contains(&t) || (numeric && digits(&n).contains(&digits(&t))) { return Ok(()); }
    Err(format!("칸에 들어간 글이 다름: \"{}\"", squeeze(now, 80)))
}

/// 기록에 계좌·카드·전화번호가 남지 않게 한다.
fn mask(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let mut j = i;
        while j < c.len() && (c[j].is_ascii_digit() || (c[j] == '-' && j > i)) { j += 1; }
        if c[i..j].iter().filter(|x| x.is_ascii_digit()).count() >= 5 { out += "***"; i = j; }
        else { out.push(c[i]); i += 1; }
    }
    out
}

/// 폰에 보여 줄 짧은 까닭.
fn brief(text: &str) -> String {
    if text.contains(" 멈춤: ") { return "내용이 바뀌어 다시 확인 필요".into(); }
    text.lines().find_map(|l| l.split_once(" 실패: ")).map(|(_, m)| squeeze(m, 60)).unwrap_or("실패".into())
}

impl Worker {
    pub fn new(lane: Lane, s: Shared) -> R<Worker> {
        Ok(Worker {
            lane, pol: s.pol, desk: s.desk, link: s.link, hand: s.hand, web: web::Web::default(), link_phone: s.droid, mob: droid::Mob::default(), phone: s.phone, uia: (lane == Lane::Pc).then(Uia::new).transpose()?, log: s.log, recents: s.recents,
            who: String::new(), me: Mine::default(), others: Each::default(), wins: HashMap::new(), refs: HashMap::new(), next_ref: 1, els: HashMap::new(),
            pics: HashMap::new(), pic_refs: HashMap::new(), taken: vec![], named: None,
            typed: (0, String::new()), front: None, cursor: (0, 0), patience: None, opening: false, skip: vec![], wanted: None, pending: None, granted: None,
        })
    }

    /// 온 차례대로 한다. 하나가 잘못돼도 다음 것은 한다.
    pub fn serve(mut self, jobs: std::sync::mpsc::Receiver<Job>) {
        for j in jobs {
            self.enter(&j.who);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.handle(j.req, j.from, j.first)));
            let _ = j.back.send(r.unwrap_or_else(|_| {
                self.leave_front();
                (self.granted, self.wanted, self.patience, self.skip) = (None, None, None, vec![]);
                (Response { ok: false, text: "엔진 내부 오류".into(), bytes: 0 }, vec![])
            }));
        }
    }

    /// 그 세션이 다루던 곳으로 바꾼다.
    fn enter(&mut self, who: &str) {
        if self.who == who { return; }
        let next = self.others.take(who);
        self.others.put(&std::mem::replace(&mut self.who, who.into()), std::mem::replace(&mut self.me, next));
    }

    fn handle(&mut self, req: Request, from: usize, first: bool) -> (Response, Vec<u8>) {
        let mut png = vec![];
        // 사용자가 폰에서 비밀번호를 넣고 있을 수 있다. 끝날 때까지 보지도 건드리지도 않는다
        if self.hand.busy() && !matches!(req, Request::Hand { mine: true, .. } | Request::Open { .. }) {
            return (Response { ok: false, text: "사용자가 폰에서 직접 하는 중. 끝난 뒤 다시 하세요 (넘긴 일이면 wait로 기다림)".into(), bytes: 0 }, png);
        }
        let r = match req {
            Request::Hand { target, what, mine } => self.hand_offer(target.as_deref(), &what, mine),
            Request::Open { code, key, sig, w, h } => self.hand_open(&code, &key, &sig, (w, h)),
            // 사용자가 PC에서 직접 하고 대화로 알려 준 경우
            Request::Approve { code, note } if !note.trim().is_empty() && self.desk.withdraw(&code, "완료", true, "사용자가 마쳤다고 함".into()) => { self.hand.take(&code); Ok("넘긴 일을 끝냄. look으로 이어서 하세요".into()) }
            Request::Deny { code } if self.desk.withdraw(&code, "거절", false, "사용자가 거절함".into()) => { self.hand.take(&code); Ok("거절함".into()) }
            Request::Look { window: None, .. } => Ok(self.windows()),
            Request::Look { window: Some(w), all, find } => self.look(&w, all, find.as_deref()),
            Request::Do { steps } => { self.drop_pending("취소", "다른 조작을 해서 취소됨"); return (self.run(&steps, from, first), vec![]) }
            Request::Approve { code, note } => match self.approve(&code, &note) {
                Ok(p) => return (self.go(p), vec![]),
                Err(e) => Err(e),
            },
            // 폰에는 화면 내용을 보내지 않는다. 자세한 결과는 `pc wait`가 받는다
            Request::Sign { code, sig } => match self.sign(&code, &sig) {
                Ok(p) => { let r = self.go(p); if r.ok { Ok("실행함".into()) } else { Err(brief(&r.text)) } }
                Err(e) => Err(e),
            },
            Request::Deny { code } => {
                if self.pending.as_ref().is_some_and(|p| p.card.code == code) {
                    self.record("deny", &Ok(code));
                    self.drop_pending("거절", "사용자가 거절함");
                    Ok("거절함".into())
                } else { Err("이미 끝난 요청".into()) }
            }
            Request::Tidy { start: true } => { self.tidy_start(true); Ok("기억함".into()) }
            Request::Tidy { .. } => {
                let r = self.tidy_end(true);
                self.record("close", &r);
                r
            }
            Request::Html { target, up } => self.web_html(&target, up),
            Request::Table { target } => self.web_table(&target),
            Request::Shot { window, max } => self.shot(&window, max.unwrap_or(1600)).map(|(t, b)| { png = b; t }),
            Request::Recent | Request::Stop | Request::Status | Request::Wait { .. } | Request::Board { .. } | Request::Fetch { .. } | Request::Bridge | Request::Reload | Request::Frame { .. } | Request::Input { .. } | Request::DroidOpen { .. } | Request::DroidNext { .. } => Ok(String::new()),
        };
        let (ok, text) = match r { Ok(t) => (true, t), Err(e) => (false, e) };
        (Response { ok, text, bytes: png.len() }, png)
    }

    fn uia(&self) -> R<&Uia> { self.uia.as_ref().ok_or_else(|| "폰 쪽에서는 창을 읽지 않음".into()) }

    // ---- 보기 ----

    fn win_id(&mut self, w: Hwnd) -> u32 {
        let pid = win::pid_of(w);
        if let Some((id, _)) = self.wins.iter().find(|(_, v)| **v == (w, pid)) { return *id; }
        let id = self.wins.keys().max().unwrap_or(&0) + 1;
        self.wins.insert(id, (w, pid));
        id
    }

    fn win_line(&mut self, w: &Win) -> String {
        let id = self.win_id(w.hwnd);
        let state = if w.front { " [앞]" } else if w.minimized { " [최소화]" } else { "" };
        format!("w{id} {} \"{}\"{state}", w.app, w.title)
    }

    fn windows(&mut self) -> String {
        let mut v: Vec<String> = win::list().iter().map(|w| self.win_line(w)).collect();
        v.extend(self.tab_lines());
        v.extend(self.droid_line());
        v.join("\n")
    }

    fn window(&self, spec: &str) -> R<Hwnd> {
        if let Some(id) = spec.strip_prefix('w').and_then(|n| n.parse::<u32>().ok()) {
            return match self.wins.get(&id) {
                Some((w, pid)) if win::pid_of(*w) == *pid => Ok(*w),
                Some(_) => Err(format!("{spec} 창이 닫혔음")),
                None => Err(format!("{spec} 창을 모름. look을 먼저 하세요")),
            };
        }
        if let Some(p) = Pick::parse(spec) { return replay::find_window(&p, spec, &self.me.before, self.patience); }
        win::find(spec).map(|w| w.hwnd).ok_or_else(|| format!("창을 못 찾음: {spec}"))
    }

    fn read(&mut self, w: Hwnd) -> R<Vec<(u32, El)>> {
        let mut els = vec![];
        for p in win::popups(w) { els.extend(self.uia()?.read(p).unwrap_or_default()); }
        els.extend(self.uia()?.read(w)?);
        let mut used = HashSet::new();
        let mut out = Vec::with_capacity(els.len());
        for e in els {
            let key = (e.hwnd, e.rid.clone());
            let known = (!e.rid.is_empty()).then(|| self.refs.get(&key).copied()).flatten().filter(|n| !used.contains(n));
            let n = known.unwrap_or_else(|| {
                let n = self.next_ref;
                self.next_ref += 1;
                if !e.rid.is_empty() { self.refs.entry(key).or_insert(n); }
                n
            });
            used.insert(n);
            out.push((n, e));
        }
        Ok(out)
    }

    fn remember(&mut self, w: Hwnd, v: &View) {
        self.me.photo = (w, v.items().to_vec());
        let els = &v.els;
        if self.els.len() > 30_000 { self.els.clear(); self.refs.clear(); self.me.seen.clear(); self.me.terms.clear(); }
        for (n, e) in els {
            self.els.insert(*n, e.clone());
            if let Some(t) = &e.screen { self.me.terms.insert(*n, t.clone()); }
        }
        self.me.seen.insert(w, v.lines());
    }

    fn look(&mut self, spec: &str, all: bool, find: Option<&str>) -> R<String> {
        if self.lane == Lane::Phone { return self.droid_look(find); }
        if let Some(t) = self.tab_spec(spec)? { return self.web_look(t, all, find); }
        self.me.web.cur = None;
        let w = self.window(spec)?;
        win::unfold(w);
        let v = self.view(w, false)?;
        self.remember(w, &v);
        self.me.cur = Some(w);
        Ok(self.page(w, &v, all, find, LOOK_LINES))
    }

    fn page(&mut self, w: Hwnd, v: &View, all: bool, find: Option<&str>, max: usize) -> String {
        let q = find.map(str::to_lowercase);
        let mut lines: Vec<String> = v.els.iter()
            .filter(|(_, e)| e.useful(all))
            .filter_map(|(n, e)| {
                let (l, hit) = (format!("e{n} {}", e.line()), |l: &str| q.as_ref().is_none_or(|q| l.to_lowercase().contains(q)));
                let screen = if all && e.screen.is_some() { e.scrollback() } else { e.screen.clone() }.unwrap_or_default();
                let t: Vec<&String> = screen.iter().filter(|t| hit(t)).collect();
                (hit(&l) || !t.is_empty()).then(|| l + &t[t.len().saturating_sub(TERM_LINES)..].iter().map(|t| format!("\n  | {t}")).collect::<String>())
            })
            .collect();
        lines.extend(v.items().iter().filter(|(_, e)| q.as_ref().is_none_or(|q| droid::says(e, q))).map(|(n, e)| format!("e{n} {}", e.line)));
        let mut out = win::info(w, &win::processes(), win::foreground()).map(|i| self.win_line(&i)).into_iter().collect::<Vec<_>>();
        match &v.pics {
            Some(Ok(_)) => if let Some(l) = out.first_mut() { l.push_str(" [사진에서 읽음]"); },
            Some(Err(e)) => out.push(format!("창 속을 읽지 못함. {e}")),
            None => {}
        }
        if lines.is_empty() { out.push("보이는 요소 없음. shot으로 확인하세요".into()); }
        let more = lines.len().saturating_sub(max);
        out.extend(lines.into_iter().take(max));
        if more > 0 { out.push(format!("… {more}개 더 있음. --find로 좁히세요")); }
        out.join("\n")
    }

    fn shot(&mut self, spec: &str, max: u32) -> R<(String, Vec<u8>)> {
        if self.lane == Lane::Phone { return self.droid_shot(max); }
        if let Some(t) = self.tab_spec(spec)? { return self.web_shot(t, max); }
        self.me.web.cur = None;
        let w = self.window(spec)?;
        win::unfold(w);
        let s = crate::shot::take(w, max.clamp(200, 2576))?;
        self.me.scale.insert(w, s.scale);
        self.me.cur = Some(w);
        Ok((format!("w{} {}x{}", self.win_id(w), s.w, s.h), s.png))
    }

    // ---- 하기 ----

    fn run(&mut self, steps: &[Step], from: usize, first: bool) -> Response {
        let t = Instant::now();
        let pc = (self.lane == Lane::Pc).then(|| {
            // 숨어 있다 다시 뜨는 창도 새 창이다 (트레이로 내려간 앱)
            (win::foreground(), self.in_use(), win::list().into_iter().map(|w| w.hwnd).collect::<HashSet<Hwnd>>())
        });
        if let Some((_, _, before)) = pc.as_ref().filter(|_| first) {
            self.me.before = before.clone();
            self.me.web.start();
        }
        self.tidy_ready(steps);
        let mut out = vec![];
        let mut ok = true;
        for (i, s) in steps.iter().enumerate() {
            let verb = s.verb();
            self.opening = first && i == 0;
            let r = verb.clone().and_then(|_| halted()).and_then(|_| self.once(s));
            let v = verb.unwrap_or("?");
            self.record(v, &r);
            match r {
                Ok(m) => out.push(format!("{} {v}: {m}", from + i + 1)),
                Err(e) => {
                    out.push(match self.wanted.take() {
                        Some(need) => format!("{} {v} 멈춤: {}", from + i + 1, self.hold(need, &steps[i..])),
                        None => format!("{} {v} 실패: {e}", from + i + 1),
                    });
                    let left = steps.len() - i - 1;
                    if left > 0 { out.push(format!("남은 {left}개는 실행하지 않음")); }
                    ok = false;
                    break;
                }
            }
        }
        self.granted = None;
        let acted = t.elapsed().as_millis();
        match &pc {
            Some((user, busy, before)) => { out.extend(self.changes(before, ok)); self.give_back(*user, *busy, before); }
            None => out.extend(self.droid_changes(ok, steps.last())),
        }
        out.push(format!("({acted}ms + 확인 {}ms)", t.elapsed().as_millis() - acted));
        Response { ok, text: out.join("\n"), bytes: 0 }
    }

    /// 마지막으로 본 뒤 달라진 것만.
    fn changes(&mut self, before: &HashSet<Hwnd>, ok: bool) -> Vec<String> {
        let mut out = vec![];
        let (procs, front) = (win::processes(), win::foreground());
        sleep(120);
        for w in win::all().into_iter().filter(|w| !before.contains(w)) {
            if let Some(i) = win::info(w, &procs, front) { out.push(format!("새 창 {}", self.win_line(&i))); }
        }
        if let Some(t) = self.me.web.cur { out.extend(self.web_changes(t, ok)); return out; }
        let Some(w) = self.me.cur else { return out };
        let Some(old) = self.me.seen.get(&w).cloned() else {
            if let Ok(v) = self.view(w, true) {
                self.remember(w, &v);
                out.push(self.page(w, &v, false, None, DIFF_LINES * 2));
            }
            return out;
        };
        let was = self.me.terms.clone();
        let (mut lines, mut term) = (vec![], vec![]);
        for wait in [0, 250] {
            sleep(wait);
            let mut v = match self.view(w, true) {
                Ok(v) => v,
                Err(_) if win::pid_of(w) == 0 => {
                    self.me.cur = None;
                    // 전에 이미 닫힌 창이면 이번 일과 상관없다
                    if before.contains(&w) { out.push("창이 닫혔음".into()); }
                    return out
                }
                Err(e) => { out.push(format!("창을 읽지 못함: {e}")); return out }
            };
            // 명령이 찍는 글이 멎을 때까지. 계속 바뀌는 화면도 있으니 3초까지만
            let t = Instant::now();
            while v.els.iter().any(|(_, e)| e.screen.is_some()) && t.elapsed() < Duration::from_secs(3) {
                sleep(200);
                let Ok(next) = self.read(w) else { break };
                let same = next.iter().filter_map(|(_, e)| e.screen.as_ref()).eq(v.els.iter().filter_map(|(_, e)| e.screen.as_ref()));
                v.els = next;
                if same { break; }
            }
            lines.clear();
            term.clear();
            let mut now = HashSet::new();
            for (n, e) in v.els.iter().filter(|(_, e)| v.pics.is_none() && e.useful(false)) {
                now.insert(*n);
                let l = e.line();
                if let (Some(s), Some(o)) = (&e.screen, was.get(n)) {
                    let add = fresh(o, s);
                    if !add.is_empty() { term.push(format!("~ e{n} [터미널]")); term.extend(add.iter().map(|t| format!("  | {t}"))); }
                }
                match old.get(n) {
                    Some(o) if *o == l => {}
                    Some(_) => lines.push(format!("~ e{n} {l}")),
                    None => lines.push(format!("+ e{n} {l}")),
                }
            }
            for (n, e) in v.items() {
                now.insert(*n);
                if old.get(n).is_none_or(|o| *o != e.line) { lines.push(format!("+ e{n} {}", e.line)); }
            }
            // 닫히는 중인 창은 속부터 비워진다
            for _ in 0..if now.is_empty() && !old.is_empty() { 20 } else { 0 } {
                if win::pid_of(w) == 0 { self.me.cur = None; out.push("창이 닫혔음".into()); return out; }
                sleep(50);
            }
            let gone = old.keys().filter(|n| !now.contains(n)).count();
            if gone > 0 { lines.push(format!("- 사라진 요소 {gone}개")); }
            self.remember(w, &v);
            if !lines.is_empty() || !term.is_empty() { break; }
        }
        if lines.is_empty() && term.is_empty() { out.push("화면 변화 없음".into()); }
        let more = lines.len().saturating_sub(DIFF_LINES);
        out.extend(lines.into_iter().take(DIFF_LINES));
        if more > 0 { out.push(format!("… {more}개 더 바뀜. look으로 확인하세요")); }
        out.extend(term);
        out
    }

    fn spot(&mut self, t: &Target, within: &Option<String>) -> R<Spot> {
        match t {
            Target::Ref(r) => {
                if let Some(p) = Pick::parse(r) { return self.find_spot(&p, r, within); }
                if let Some((w, e)) = r.strip_prefix('e').and_then(|n| self.pics.get(&n.parse().ok()?)) { return Ok(Spot::Pic(*w, Box::new(e.clone()))); }
                Ok(Spot::El(Box::new(self.el(r, within)?)))
            }
            Target::At([x, y]) => {
                let w = match within { Some(s) => self.window(s)?, None => self.me.cur.ok_or("좌표를 쓸 때는 in에 창을 적으세요")? };
                let s = self.me.scale.get(&w).copied().ok_or("좌표를 쓰기 전에 shot을 먼저 하세요")?;
                let r = win::rect(w);
                Ok(Spot::At(w, r.left + (*x as f64 / s) as i32, r.top + (*y as f64 / s) as i32))
            }
        }
    }

    fn el(&mut self, r: &str, within: &Option<String>) -> R<El> {
        const FLAT: &str = "사진에서 읽은 것이라 글을 바로 넣을 수 없음. 눌러서 고른 뒤 type을 쓰세요";
        if let Some(p) = Pick::parse(r) { return match self.find_spot(&p, r, within)? { Spot::El(e) => Ok(*e), _ => Err(FLAT.into()) }; }
        let n: u32 = r.strip_prefix('e').and_then(|n| n.parse().ok()).ok_or_else(|| format!("요소 번호가 아님: {r}"))?;
        if self.pics.contains_key(&n) { return Err(FLAT.into()); }
        self.els.get(&n).cloned().ok_or_else(|| format!("{r}를 모름. look을 다시 하세요"))
    }

    fn locate(&mut self, s: &Spot) -> R<(Hwnd, i32, i32)> {
        match s {
            Spot::El(e) => { let (x, y) = e.center()?; Ok((e.hwnd, x, y)) }
            Spot::At(w, x, y) => Ok((*w, *x, *y)),
            Spot::Pic(w, e) => { let (x, y) = e.center(); Ok((*w, x, y)) }
        }
    }

    /// 누를 것의 이름. 좌표로 누를 때는 그 자리에 있던 가장 작은 요소.
    fn name_at(&mut self, s: &Spot) -> String {
        match s {
            Spot::El(e) if matches!(e.kind_name(), "edit" | "doc") => String::new(),
            Spot::El(e) => e.name.clone(),
            Spot::Pic(_, e) => e.name.clone(),
            Spot::At(w, x, y) => self.under(*w, *x, *y).map(|e| e.name).unwrap_or_default(),
        }
    }

    /// 그 자리에 있는 것. look 없이 shot만 보고 누를 수도 있어 지금 읽어서 본다.
    fn under(&mut self, w: Hwnd, x: i32, y: i32) -> Option<El> { top(self.read(w).ok()?, x, y) }

    fn gate(&mut self, name: &str, w: Hwnd) -> R<()> {
        let n = name.split('(').next().unwrap_or("").trim().to_lowercase();
        if ["시작", "확인", "포맷", "start", "ok", "format"].contains(&n.as_str()) && self.format_window(w, name) {
            return self.ask(&format!("디스크 포맷: {}", win::title(w)), w);
        }
        match self.pol.gate(name) {
            Gate::Free => Ok(()),
            Gate::UserOnly => Err(format!("\"{name}\"은(는) 사용자가 직접 눌러야 함")),
            Gate::Ask => self.ask(name, w),
        }
    }

    /// 지금 Enter를 치면 디스크를 지우는 명령이 실행되는지. `more`는 이제 칠 글.
    fn gate_command(&mut self, w: Hwnd, more: &str) -> R<()> {
        if !self.pol.ask_format { return Ok(()); }
        let typed = if self.typed.0 == w { self.typed.1.as_str() } else { "" };
        let mut lines = vec![format!("{typed}{more}")];
        // 위쪽 화살표로 부른 명령이나 사용자가 쳐 둔 것은 화면에만 있다
        let term = win::is_terminal(w);
        if term { sleep(60); }
        for t in if term { self.uia()?.read(w).unwrap_or_default() } else { vec![] }.into_iter().filter_map(|e| e.screen) {
            let Some(last) = t.last() else { continue };
            lines.push(format!("{last}{more}"));
            // 긴 명령은 다음 줄로 넘어간다
            if let [.., up, _] = t.as_slice() && up.chars().count() >= 60 { lines.push(format!("{up}{last}{more}")); }
            if last.trim_start().to_lowercase().starts_with("diskpart>") { lines.push(format!("DISKPART> {typed}{more}")); }
        }
        match lines.iter().flat_map(|l| l.lines()).find_map(wipes_disk) {
            Some(c) => self.ask(&format!("디스크 포맷: {}", squeeze(&c, 200)), w),
            None => Ok(()),
        }
    }

    /// 줄바꿈이 든 글을 넣기 전에.
    fn gate_lines(&mut self, w: Hwnd, text: &str) -> R<()> {
        if text.contains('\n') && self.pol.asks_key(&exe(w), "enter") { self.ask("줄바꿈이 든 글 입력 (Enter로 발송될 수 있음)", w)?; }
        if text.contains(['\n', '\r']) { self.gate_command(w, text)?; }
        Ok(())
    }

    /// 키를 누르기 전에. `name`은 그 키를 받을 요소.
    fn gate_key(&mut self, w: Hwnd, combo: &str, name: &str) -> R<()> {
        let c = combo.to_lowercase();
        if self.pol.asks_key(&exe(w), &c) { self.ask(&format!("{combo} · {name}"), w)?; }
        else if matches!(c.as_str(), "enter" | "return" | "space") { self.gate(name, w)?; }
        let enter = is_enter(&c);
        if enter { self.gate_command(w, "")?; }
        // 포맷 창에서는 Enter나 Alt+S로도 시작된다
        if (enter || c.starts_with("alt+") && c != "alt+f4") && self.format_window(w, "") { self.ask(&format!("디스크 포맷: {}", win::title(w)), w)?; }
        Ok(())
    }

    /// 드라이브를 포맷하는 창인지. 탐색기·디스크 관리의 「포맷 …」 창과 설정의 포맷 확인.
    fn format_window(&self, w: Hwnd, name: &str) -> bool {
        if !self.pol.ask_format { return false; }
        let is = |s: &str| { let s = s.trim().to_lowercase(); ["포맷", "format"].iter().any(|k| s == *k || s.starts_with(&format!("{k} ")) || s.starts_with(&format!("{k}("))) };
        if !is(&win::title(w)) && !is(name) { return false; }
        // 파일 시스템을 고르는 칸이 있어야 포맷 창이다. 끝났다는 알림 창에는 없다
        let els = self.uia().and_then(|u| u.read(w)).unwrap_or_default();
        els.iter().any(|e| e.kind_name() == "combo") && (is(&win::title(w)) || els.iter().any(|e| e.kind_name() == "button" && ["취소", "cancel"].contains(&e.name.to_lowercase().as_str())))
    }

    fn hold(&mut self, need: Consent, steps: &[Step]) -> String {
        let code = new_code();
        let mut shown: Vec<String> = need.facts.iter().take(FACTS).cloned().collect();
        if need.facts.len() > FACTS { shown.push(format!("그 밖에 {}줄", need.facts.len() - FACTS)); }
        let until = if self.pol.approve_minutes == 0 { 0 } else { now_ms() + self.pol.approve_minutes * 60_000 };
        // 한 번 쓴 서명을 다시 쓸 수 없게 매번 다른 값을 넣는다
        let body = serde_json::json!({
            "code": code, "nonce": random_hex(16), "what": need.what, "place": need.place, "facts": shown, "until": until,
        }).to_string();
        let mut text = format!("승인 필요 [{code}]\n  {}\n  {}", need.what, need.place);
        for f in &shown { text += &format!("\n  - {f}"); }
        if Phone::load(&self.phone).is_some() {
            text += &format!("\n  폰 앱에 요청을 보냄{}. 결과: wait {code}", if self.desk.phone_near() { "" } else { " (지금은 폰이 연결돼 있지 않음)" });
        }
        text += &format!("\n  사용자가 대화에서 승인하면: approve {code} \"사용자가 한 말\"");
        let card = Card { lane: self.lane, code, what: need.what.clone(), place: need.place.clone(), body, until };
        self.desk.open(card.clone());
        self.pending = Some(Pending { card, need, steps: steps.to_vec(), who: self.who.clone() });
        text
    }

    fn drop_pending(&mut self, end: &str, why: &str) {
        if let Some(p) = self.pending.take() && let Some(c) = self.desk.take(&p.card.code) {
            self.desk.done(c, end, false, why.into());
        }
    }

    /// 번호는 한 번만 쓸 수 있다. 틀리거나 지난 번호면 아무것도 실행하지 않는다.
    fn claim(&mut self, code: &str) -> R<Pending> {
        if self.pending.as_ref().is_none_or(|p| p.card.code != code) {
            return Err("그 번호로 기다리는 동작이 없음. 다른 조작을 했거나 이미 쓴 번호".into());
        }
        let p = self.pending.take().ok_or("기다리는 동작이 없음")?;
        self.desk.take(code).ok_or("승인 번호가 만료됨. 다시 요청하세요")?;
        Ok(p)
    }

    fn approve(&mut self, code: &str, note: &str) -> R<Pending> {
        if note.trim().is_empty() { return Err("사용자가 한 말을 함께 적으세요".into()); }
        let p = self.claim(code)?;
        self.record("approve", &Ok(format!("{} | {} | 사용자: {}", p.need.what, p.need.place, squeeze(note, 200))));
        Ok(p)
    }

    /// 서명이 틀리면 요청을 그대로 둔다. 남이 틀린 서명을 보내 요청을 없앨 수 없게.
    fn sign(&mut self, code: &str, sig: &str) -> R<Pending> {
        let phone = Phone::load(&self.phone).ok_or("등록된 폰이 없음")?;
        let p = self.pending.as_ref().filter(|p| p.card.code == code).ok_or("이미 끝난 요청")?;
        if !phone.signed(&p.card.body, sig) {
            self.record("sign", &Err("서명이 맞지 않음".into()));
            return Err("서명이 맞지 않음".into());
        }
        let p = self.claim(code)?;
        self.record("sign", &Ok(format!("{} | {} | 폰: {}", p.need.what, p.need.place, phone.name)));
        Ok(p)
    }

    fn go(&mut self, p: Pending) -> Response {
        self.enter(&p.who);
        if self.lane == Lane::Pc && self.pol.ask_window {
            // PC의 승인 창이 버튼을 가리고 있을 수 있다. 닫히고 손이 마우스에서 떨어질 틈을 준다
            for _ in 0..40 {
                if !crate::notice::asking(&p.card.code) { break; }
                sleep(25);
            }
            sleep(300);
        }
        self.granted = Some(p.need);
        let r = self.run(&p.steps, 0, true);
        let end = if r.ok { "승인" } else if self.pending.is_some() { "다시 확인" } else { "실패" };
        self.desk.done(p.card, end, r.ok, r.text.clone());
        r
    }

    fn ask(&mut self, what: &str, w: Hwnd) -> R<()> {
        let v = self.view(self.me.cur.unwrap_or(w), false).unwrap_or(View { els: vec![], pics: None });
        let photo = !v.items().is_empty();
        let mut lines: Vec<String> = v.els.iter()
            .filter(|(_, e)| e.useful(false) && !e.password && (e.kind_name() != "button" || is_money(&e.name)))
            .map(|(_, e)| match &e.value {
                Some(v) if !v.is_empty() && *v != e.name => format!("{}: {v}", e.name),
                _ => e.name.clone(),
            })
            .map(|l| squeeze(l.trim_start_matches(": "), 120)).filter(|l| !l.is_empty()).collect();
        lines.extend(v.items().iter().map(|(_, e)| squeeze(&photo::mended(e), 120)).filter(|l| !l.is_empty()));
        let place = format!("{} · {}{}", exe(w).trim_end_matches(".exe"), win::title(w), if photo { " (사진에서 읽음)" } else { "" });
        self.consent(Consent { what: what.into(), place, facts: facts(&lines) })
    }

    fn consent(&mut self, need: Consent) -> R<()> {
        // 승인받은 뒤 버튼·창·금액·받는 사람이 달라졌으면 다시 묻는다
        if self.granted.take().is_some_and(|g| g == need) { return Ok(()); }
        self.wanted = Some(need);
        Err("승인 필요".into())
    }

    fn target(&mut self, w: Hwnd) {
        // 메뉴 같은 임시 창은 본 창을 그대로 대상으로 둔다
        if !win::title(w).is_empty() || self.me.cur.is_none() { self.me.cur = Some(w); }
    }

    fn unmoved(&self) -> R<()> {
        let (a, b) = (input::cursor(), self.cursor);
        if self.pol.stop_on_mouse && (a.0 - b.0).abs().max((a.1 - b.1).abs()) > 8 {
            return Err("사용자가 마우스를 움직여 멈춤".into());
        }
        Ok(())
    }

    fn point(&mut self, w: Hwnd, x: i32, y: i32) -> R<()> {
        self.take_front()?;
        if !win::title(w).is_empty() { win::activate(w)?; }
        win::guard_point(w, x, y)?;
        input::move_to(x, y)?;
        self.cursor = input::cursor();
        Ok(())
    }

    /// 키보드를 받을 창을 앞에 두고, 비밀번호 칸이면 멈춘다. 포커스가 있는 요소의 이름을 돌려준다.
    fn keyboard(&mut self, within: &Option<String>) -> R<(Hwnd, String)> {
        let w = match within { Some(s) => self.window(s)?, None => self.me.cur.ok_or("어느 창인지 in에 적으세요")? };
        self.me.cur = Some(w);
        let aim = self.me.aim.take().filter(|a| a.hwnd == w);
        self.take_front()?;
        win::activate(w)?;
        // 뒤에서 고른 칸이면 이제 진짜로 그 칸에 초점을 둔다
        if let Some(e) = aim { self.focus_on(&e)?; }
        win::check_front(win::pid_of(w))?;
        let (name, password) = self.uia()?.focused().unwrap_or_default();
        if password { return Err("비밀번호 칸은 사용자가 직접 입력해야 함".into()); }
        Ok((w, name))
    }

    fn focus_on(&self, e: &El) -> R<()> {
        e.focus()?;
        // 초점이 옮겨 가기 전에 치면 앞 글자가 사라진다. 초점을 알려 주지 않는 앱도 있어 오래 기다리지는 않는다
        let t = Instant::now();
        while !(e.has_focus() && win::has_keyboard(win::foreground())) && t.elapsed() < Duration::from_millis(400) { sleep(10); }
        sleep(40);
        Ok(())
    }

    fn step(&mut self, s: &Step) -> R<String> {
        if s.repeat.is_some() { return self.repeat(s); }
        if self.lane == Lane::Phone && s.verbs() != ["wait"] { return self.droid_step(s); }
        if s.r#as.is_some() && match &s.r#in { Some(t) => self.tab_spec(t)?, None => self.me.web.cur }.is_some() { return Err(photo::NO_AS.into()); }
        if let Some(r) = self.web_step(s) { self.me.aim = None; return r; }
        for (t, right, times) in [(&s.click, false, 1), (&s.double, false, 2), (&s.right, true, 1)] {
            let Some(t) = t else { continue };
            let mut spot = self.spot(t, &s.r#in)?;
            let seen = self.photo_under(&mut spot)?;
            let name = match &seen { Ok(e) => e.name.clone(), Err(n) => n.clone() };
            let w = match &spot { Spot::El(e) => e.hwnd, Spot::At(w, ..) | Spot::Pic(w, _) => *w };
            match &seen { Ok(e) => self.photo_gate(&e.names, w)?, Err(n) => self.gate(n, w)? }
            if let Some(n) = &s.r#as { if seen.is_err() { return Err(photo::NO_AS.into()); } let (_, x, y) = self.locate(&spot)?; self.photo_name(w, n, (x, y))?; }
            self.target(w);
            if let Spot::El(e) = &spot && !s.mouse && !right {
                if times == 1 && self.aim_at(s, e) { return Ok(format!("\"{}\" 칸을 고름", e.name)); }
                if let Some(r) = e.press(times == 2) { return r.map(|how| format!("\"{}\" {how}", e.name)); }
            }
            let (w, x, y) = self.locate(&spot)?;
            self.point(w, x, y)?;
            input::click(right, times)?;
            return Ok(format!("\"{name}\" 마우스 클릭"));
        }
        if let Some(t) = &s.hover {
            let mut sp = self.spot(t, &s.r#in)?;
            let seen = if s.r#as.is_some() || matches!(sp, Spot::Pic(..)) { self.photo_under(&mut sp)?.is_ok() } else { false };
            let (w, x, y) = self.locate(&sp)?;
            self.target(w);
            if let Some(n) = &s.r#as { return if seen { self.photo_name(w, n, (x, y)) } else { Err(photo::NO_AS.into()) }; }
            self.point(w, x, y)?;
            return Ok("올려 둠".into());
        }
        if let Some(t) = &s.drag {
            let (mut from, to) = (self.spot(t, &s.r#in)?, self.spot(s.to.as_ref().ok_or("drag에는 to가 필요함")?, &s.r#in)?);
            // 밀어서 결제하는 단추도 있다
            if let Ok(e) = self.photo_under(&mut from)? { let (w, ..) = self.locate(&from)?; self.photo_gate(&e.names, w)?; }
            let ((w, x, y), (w2, x2, y2)) = (self.locate(&from)?, self.locate(&to)?);
            self.target(w);
            self.point(w, x, y)?;
            win::guard_point(w2, x2, y2)?;
            input::button(true)?;
            let moved = (1..=12).try_for_each(|i| { sleep(8); input::move_to(x + (x2 - x) * i / 12, y + (y2 - y) * i / 12) });
            // 옮기다 실패해도 단추는 반드시 뗀다
            sleep(60);
            input::button(false)?;
            self.cursor = input::cursor();
            return moved.map(|_| "끌어 놓음".into());
        }
        if let Some(t) = &s.scroll {
            let sp = self.spot(t, &s.r#in)?;
            let n = s.amount.unwrap_or(3).clamp(-50, 50);
            if let Some(r) = self.scroll_behind(s, &sp, n) { return r; }
            let (w, x, y) = self.locate(&sp)?;
            self.target(w);
            self.point(w, x, y)?;
            for _ in 0..n.abs() { input::wheel(n.signum())?; sleep(10); }
            return Ok(format!("{}칸", n));
        }
        if let Some(r) = &s.set {
            let e = self.el(r, &s.r#in)?;
            let text = s.text.as_deref().ok_or("set에는 text가 필요함")?;
            if e.password { return Err("비밀번호 칸은 사용자가 직접 입력해야 함".into()); }
            self.target(e.hwnd);
            let was = e.value_now();
            e.set(text)?;
            // 받아들인 척만 하는 칸이 있다. 모르고 Enter를 치면 엉뚱한 것이 나간다
            if let Some(was) = was.filter(|w| matches!(e.kind_name(), "edit" | "doc") && w != text) {
                let same = || e.value_now().is_some_and(|n| n == was && (text.is_empty() || check_typed(text, &n).is_err()));
                let t = Instant::now();
                while same() { if t.elapsed() > Duration::from_millis(500) { return Err("넣었지만 칸이 그대로임. type을 쓰세요".into()); } sleep(20); }
            }
            return Ok(format!("\"{}\"에 {}자 넣음", e.name, text.chars().count()));
        }
        if let Some(text) = &s.r#type {
            let mut within = s.r#in.clone();
            let into = s.into.as_ref().map(|r| self.el(r, &s.r#in)).transpose()?;
            if into.as_ref().is_some_and(|e| e.password) { return Err("비밀번호 칸은 사용자가 직접 입력해야 함".into()); }
            if let Some(r) = self.type_behind(s, into.as_ref(), text) { return r; }
            if let Some(e) = &into {
                self.target(e.hwnd);
                self.take_front()?;
                self.me.aim = None;
                if !win::title(e.hwnd).is_empty() { win::activate(e.hwnd)?; }
                self.focus_on(e)?;
                within = None;
            }
            let (w, _) = self.keyboard(&within)?;
            if text.contains(['\n', '\r']) { self.gate_lines(w, text)?; win::activate(w)?; }
            if self.typed.0 != w { self.typed = (w, String::new()); }
            let pid = win::pid_of(w);
            let chars: Vec<char> = text.chars().collect();
            // 한꺼번에 보내면 글자가 바뀌어 들어가는 앱이 있어 한 자씩 보낸다 (카카오톡)
            for (i, c) in chars.iter().enumerate() {
                if i % 8 == 0 { halted()?; win::check_front(pid)?; }
                input::text(c.encode_utf8(&mut [0; 4]))?;
                if matches!(c, '\n' | '\r') { self.typed.1.clear(); } else { self.typed.1.push(*c); }
                sleep(4);
            }
            if let Some(e) = &into && !text.is_empty() {
                sleep(60);
                if let Some(now) = e.value_now() { check_typed(text, &now)?; }
            }
            return Ok(format!("{}자 입력", chars.len()));
        }
        if let Some(combo) = &s.key {
            let keys = input::parse(combo)?;
            if let Some(r) = self.key_behind(s, combo, &keys) { return r; }
            let (w, name) = self.keyboard(&s.r#in)?;
            let c = combo.to_lowercase();
            self.gate_key(w, combo, &name)?;
            win::activate(w)?;
            win::check_front(win::pid_of(w))?;
            input::press(&keys)?;
            if is_enter(&c) || matches!(c.as_str(), "esc" | "escape" | "ctrl+c") { self.typed.1.clear(); }
            return Ok(combo.clone());
        }
        if let Some(spec) = &s.focus {
            let w = self.window(spec)?;
            self.take_front()?;
            if let Some(f) = &mut self.front { f.stay = true; }
            win::activate(w)?;
            self.me.cur = Some(w);
            return Ok(win::title(w));
        }
        if let Some(what) = &s.open { return self.open(what); }
        if let Some(spec) = &s.close {
            let w = self.window(spec)?;
            if s.new && self.me.before.contains(&w) { return Ok("전부터 열려 있던 창이라 둠".into()); }
            let name = win::title(w);
            win::close(w)?;
            let t = Instant::now();
            while win::usable(w) { if t.elapsed() > Duration::from_secs(3) { return Err(format!("\"{name}\" 창이 닫히지 않음. 저장할지 묻고 있을 수 있음")); } sleep(50); }
            if self.me.cur == Some(w) { self.me.cur = None; }
            return Ok(name);
        }
        if let Some(q) = &s.wait_for {
            let w = match &s.r#in { Some(s) => self.window(s)?, None => self.me.cur.ok_or("어느 창인지 in에 적으세요")? };
            self.me.cur = Some(w);
            let (t, wants) = (Instant::now(), replay::wants(q));
            let limit = Duration::from_millis(s.wait.unwrap_or(5000).min(60_000));
            loop {
                halted()?;
                let v = self.view(w, false)?;
                let hit = wants.iter().any(|(pick, q)| if let Some(p) = pick { v.shows(p) } else { v.says(q) || v.els.iter().any(|(_, e)| e.useful(false) && (e.line().to_lowercase().contains(q) || e.screen.iter().flatten().any(|l| l.to_lowercase().contains(q)))) });
                if hit { return Ok(format!("{}ms 만에 나타남", t.elapsed().as_millis())); }
                if t.elapsed() > limit { return Err("기다려도 나타나지 않음".into()); }
                sleep(100);
            }
        }
        if let Some(ms) = s.wait {
            let end = Instant::now() + Duration::from_millis(ms.min(30_000));
            while Instant::now() < end { halted()?; sleep(20.min(ms)); }
            return Ok(format!("{ms}ms"));
        }
        Err("할 일이 없는 단계".into())
    }

    /// 탐색기를 거쳐 연다. 엔진의 관리자 권한이 새 프로그램으로 넘어가지 않는다.
    fn open(&mut self, what: &str) -> R<String> {
        use windows::Win32::Storage::FileSystem::SearchPathW;
        use windows::core::{HSTRING, w};
        if what.contains('"') { return Err("이름에 따옴표를 쓸 수 없음".into()); }
        let mut buf = [0u16; 1024];
        let n = unsafe { SearchPathW(None, &HSTRING::from(what), w!(".exe"), Some(&mut buf), None) } as usize;
        let path = if n > 0 && n < buf.len() { String::from_utf16_lossy(&buf[..n]) } else { what.to_string() };
        let (user, before) = (win::foreground(), win::list().into_iter().map(|w| w.hwnd).collect::<HashSet<Hwnd>>());
        std::process::Command::new("explorer.exe").arg(&path).spawn().map_err(|e| e.to_string())?;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(6) {
            halted()?;
            sleep(100);
            let (procs, front) = (win::processes(), win::foreground());
            let new = win::all().into_iter().filter(|w| !before.contains(w)).find_map(|w| win::info(w, &procs, front));
            if let Some(i) = new {
                // 새 창이 사용자의 자판을 가로채지 않게 바로 돌려놓는다
                if self.pol.background && self.front.is_none() && user != i.hwnd && self.in_use() && win::usable(user) { sleep(60); let _ = win::activate(user); }
                sleep(300);
                self.me.cur = Some(i.hwnd);
                return Ok(format!("{} ({}ms)", self.win_line(&i), t.elapsed().as_millis()));
            }
        }
        Ok("열기를 요청함. 새 창은 뜨지 않음".into())
    }

    fn record(&self, verb: &str, r: &R<String>) {
        use windows::Win32::System::SystemInformation::GetLocalTime;
        let t = unsafe { GetLocalTime() };
        let (ok, m) = match r { Ok(m) => (true, m), Err(m) => (false, m) };
        let app = if self.lane == Lane::Phone { self.droid_host() } else if self.me.web.cur.is_some() { self.web.host() } else { self.me.cur.map(exe).unwrap_or_default() };
        let line = serde_json::json!({
            "time": format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond), "app": app, "do": verb, "ok": ok, "result": mask(m),
        });
        let _ = std::fs::create_dir_all(&self.log);
        let file = self.log.join(format!("{}-{:02}-{:02}.jsonl", t.wYear, t.wMonth, t.wDay));
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) { let _ = writeln!(f, "{line}"); }
    }
}

/// 터미널 화면에서 새로 찍힌 줄. 위로 밀려 올라간 만큼 맞춰 보고, 맞지 않으면(화면을 새로 그림) 전에 없던 줄만.
fn fresh(old: &[String], new: &[String]) -> Vec<String> {
    if old == new { return vec![]; }
    if old.len() < 2 { return new.to_vec(); }
    // 마지막 줄은 글을 치는 자리라 바뀐다
    let keep = &old[..old.len().saturating_sub(1)];
    for up in 0..keep.len() {
        let k = &keep[up..];
        if new.len() >= k.len() && new[..k.len()] == *k && k.iter().any(|l| !l.is_empty()) { return new[k.len()..].to_vec(); }
    }
    new.iter().filter(|l| !l.is_empty() && !old.contains(l)).cloned().collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn new_terminal_lines() {
        let v = |s: &str| s.split('/').map(str::to_string).collect::<Vec<_>>();
        let f = |a: &str, b: &str| super::fresh(&v(a), &v(b)).join("/");
        assert_eq!(f("PS>", "PS> echo 1/1/PS>"), "PS> echo 1/1/PS>");
        assert_eq!(f("a/b/PS>", "a/b/PS> ls/x/PS>"), "PS> ls/x/PS>");
        assert_eq!(f("a/b/c/PS>", "c/PS> ls/x/PS>"), "PS> ls/x/PS>");
        assert_eq!(f("a/b/PS>", "a/b/PS>"), "");
        assert_eq!(f("상태 1/메뉴/끝", "상태 2/메뉴/끝"), "상태 2");
    }

    #[test]
    fn money_lines() {
        for l in ["text \"합계 12,000원\"", "₩9,900", "total $5"] { assert!(super::is_money(l), "{l}"); }
        for l in ["회원가입", "3개", "원하는 상품"] { assert!(!super::is_money(l), "{l}"); }
    }

    #[test]
    fn facts_for_consent() {
        let v = |l: &[&str]| super::facts(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            v(&["배송 1건 중 1", "멀티탭 3m, 1개", "수량 1개 / 무료배송", "결제수단", "총 상품 가격", "24,900원", "쿠폰할인", "-500원", "배송비", "0원", "총 결제 금액", "24,400원"]),
            ["상품: 멀티탭 3m, 1개 (수량 1개 / 무료배송)", "총 결제 금액: 24,400원", "총 상품 가격: 24,900원", "쿠폰할인: -500원", "배송비: 0원"],
        );
        assert_eq!(v(&["홈", "받는 분", "김철수", "이체금액", "50,000원", "수수료", "면제", "확인"]), ["받는 분: 김철수", "이체금액: 50,000원", "수수료: 면제"]);
        assert_eq!(v(&["예금주: 김철수", "합계 9,900원", "합계 9,900원"]), ["예금주: 김철수", "합계 9,900원"]);
        assert_eq!(v(&["총 결제금액", "84,300 원", "9,900원", "쿠폰 3장", "1,000원"]), ["총 결제금액: 84,300 원", "9,900원", "1,000원"]);
        assert!(v(&["홈", "검색", "3개"]).is_empty());
    }

    #[test]
    fn typed_text_is_checked() {
        use super::check_typed;
        assert!(check_typed("메시지 - Claude\n둘째", "앞 글 메시지 - Claude\r둘째").is_ok());
        assert!(check_typed("메시지 - Claude", "메시지 --Claude").is_err());
        assert!(check_typed("01012345678", "010-1234-5678").is_ok());
        assert!(check_typed("01012345678", "010-1234-567").is_err());
    }

    #[test]
    fn mask_long_numbers() {
        assert_eq!(super::mask("계좌 110-123-456789 로"), "계좌 *** 로");
        assert_eq!(super::mask("3칸, 2026"), "3칸, 2026");
    }
}

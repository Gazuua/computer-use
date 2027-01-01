//! 요청을 순서대로 처리한다. PC와 폰에 하나씩 있고, 저마다 한 번에 하나만 한다.
mod behind;
mod consent;
mod droid;
mod hand;
mod photo;
mod ready;
mod replay;
mod rounds;
mod sum;
mod tidy;
mod web;

use crate::chrome::Link;
use crate::desk::{Card, Desk, new_code, now_ms};
use crate::droid::Droid;
use crate::hand::Hand;
use crate::input;
use crate::lane::{Each, Job, Lane, Recents, is_phone};
use crate::phone::{Phone, random_hex};
use crate::pick::Pick;
use crate::policy::{Gate, Policy, To, is_secret, strictest, wipes_disk};
use crate::proto::{Request, Response, Step, Target};
use crate::saved::ENDED;
use crate::uia::{El, Told, Uia, squeeze};
use crate::win::{self, Hwnd, Win};
use consent::{Consent, Pending, facts, is_money, presses};
pub use photo::Still;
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

const OWN: &str = "비밀번호 · 카드번호 같은 칸은 사용자가 직접 입력해야 함";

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
    /// 찍은 그림의 배율과 그때 창의 크기
    scale: HashMap<Hwnd, (f64, (i32, i32))>,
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
    /// 승인받아 지금 하는 중인 것
    doing: Option<Card>,
}

/// 그 자리를 품은 가장 작은 요소.
fn top(els: &[(u32, El)], x: i32, y: i32, ok: impl Fn(&El) -> bool) -> Option<&El> {
    els.iter().map(|(_, e)| e)
        .filter(|e| e.useful(false) && ok(e) && x >= e.rect.left && x < e.rect.right && y >= e.rect.top && y < e.rect.bottom)
        .min_by_key(|e| (e.rect.right - e.rect.left) as i64 * (e.rect.bottom - e.rect.top) as i64)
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
pub fn mask(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let digit = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    // 1234 5678처럼 띄어 쓴 카드번호. 한두 자리 숫자가 이어진 것은 번호가 아니다
    let gap = |j: usize| c[j] == ' ' && j >= 3 && (1..=3).all(|k| digit(j - k)) && (1..=3).all(|k| digit(j + k));
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let mut j = i;
        while j < c.len() && (digit(j) || j > i && (c[j] == '-' || gap(j))) { j += 1; }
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
            typed: (0, String::new()), front: None, cursor: (0, 0), patience: None, opening: false, skip: vec![], wanted: None, pending: None, granted: None, doing: None,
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
                if let Some(c) = self.doing.take() { self.desk.done(c, "실패", false, "엔진 내부 오류".into()); }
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
        let ours = matches!(&req, Request::Approve { code, .. } | Request::Sign { code, .. } | Request::Deny { code } if self.desk.lane(code) == Some(Lane::Clock));
        let r = match req {
            req if ours => self.answer(&req),
            Request::Hand { target, what, mine } => self.hand_offer(target.as_deref(), &what, mine),
            Request::Open { code, key, sig, w, h } => self.hand_open(&code, &key, &sig, (w, h)),
            // 사용자가 PC에서 직접 하고 대화로 알려 준 경우
            Request::Approve { code, note } if !note.trim().is_empty() && self.desk.withdraw(&code, "완료", true, "사용자가 마쳤다고 함".into()) => { self.hand.take(&code); Ok("넘긴 일을 끝냄. look으로 이어서 하세요".into()) }
            Request::Deny { code } if self.desk.withdraw(&code, "거절", false, "사용자가 거절함".into()) => { self.hand.take(&code); Ok("거절함".into()) }
            Request::Look { window: None, .. } => Ok(self.windows()),
            Request::Look { window: Some(w), all, find } => self.look(&w, all, find.as_deref()),
            Request::Do { steps, brief } => { self.drop_pending("취소", "다른 조작을 해서 취소됨"); return (self.run(&steps, from, first, brief), vec![]) }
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
        let r = win::rect(w);
        self.me.scale.insert(w, (s.scale, (r.right - r.left, r.bottom - r.top)));
        self.me.cur = Some(w);
        Ok((format!("w{} {}x{}", self.win_id(w), s.w, s.h), s.png))
    }

    // ---- 하기 ----

    fn run(&mut self, steps: &[Step], from: usize, first: bool, brief: bool) -> Response {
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
        // 앞의 일에서 더한 금액을 이어 쓰지 않는다
        *self.droid_sum() = None;
        let mut out = vec![];
        let mut ok = true;
        for (i, s) in steps.iter().enumerate() {
            let verb = s.verb();
            self.opening = first && i == 0;
            let r = verb.clone().and_then(|_| halted()).and_then(|_| self.once(s));
            let v = verb.unwrap_or("?");
            self.record(v, &r);
            let left = match steps.len() - i - 1 { 0 => None, n => Some(format!("남은 {n}개는 실행하지 않음")) };
            match r {
                Ok(m) if (s.stop.is_some() || s.sum.is_some() && self.droid_sum().is_none()) && ![replay::HERE, replay::NONE].contains(&m.as_str()) => {
                    out.push(format!("{}{ENDED}{m}", from + i + 1));
                    out.extend(left);
                    break;
                }
                Ok(m) => out.push(format!("{} {v}: {m}", from + i + 1)),
                Err(e) => {
                    out.push(match self.wanted.take() {
                        Some(need) => format!("{} {v} 멈춤: {}", from + i + 1, self.hold(need, &steps[i..])),
                        None => format!("{} {v} 실패: {e}", from + i + 1),
                    });
                    out.extend(left);
                    ok = false;
                    break;
                }
            }
        }
        self.granted = None;
        let acted = t.elapsed().as_millis();
        // 크롬 탭에서 끝났으면 어느 탭인지는 알려야 한다
        let skip = brief && ok && (pc.is_none() || self.me.web.cur.is_none());
        match &pc {
            Some((user, busy, before)) => { if !skip { out.extend(self.changes(before, ok)); } self.give_back(*user, *busy, before); }
            None => if !skip { out.extend(self.droid_changes(ok)) },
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
                let (s, size) = self.me.scale.get(&w).copied().ok_or("좌표를 쓰기 전에 shot을 먼저 하세요")?;
                let r = win::rect(w);
                if size != (r.right - r.left, r.bottom - r.top) { return Err("찍은 뒤에 창 크기가 바뀜. shot을 다시 하세요".into()); }
                Ok(Spot::At(w, r.left + (*x as f64 / s) as i32, r.top + (*y as f64 / s) as i32))
            }
        }
    }

    fn el(&mut self, r: &str, within: &Option<String>) -> R<El> {
        const FLAT: &str = "사진에서 읽은 것이라 글을 바로 넣을 수 없음. 눌러서 고른 뒤 type을 쓰세요";
        if let Some(p) = Pick::parse(r) { return match self.find_spot(&p, r, within)? { Spot::El(e) => Ok(*e), _ => Err(FLAT.into()) }; }
        let n: u32 = r.strip_prefix('e').and_then(|n| n.parse().ok()).ok_or_else(|| format!("요소 번호가 아님: \"{r}\". look에 보이는 e12나, button \"이름\" 모양으로 적으세요"))?;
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

    /// 그 자리를 누르면 눌리는 것의 이름들. 이름 없는 단추일 수도 있어 눌리는 것과 이름 있는 것을 함께 본다.
    fn told_at(&self, els: &[(u32, El)], x: i32, y: i32) -> R<Told> {
        let mut out = Told::default();
        for e in [top(els, x, y, |e| !e.name.is_empty()), top(els, x, y, |e| e.acts)].into_iter().flatten() {
            let t = self.uia()?.told(e)?;
            out.button |= t.button;
            for n in t.names { if !out.names.contains(&n) { out.names.push(n); } }
        }
        Ok(out)
    }

    /// 그 자리에 있는 것. look 없이 shot만 보고 누를 수도 있어 지금 읽어서 본다.
    fn under(&mut self, w: Hwnd, x: i32, y: i32) -> Option<El> { top(&self.read(w).ok()?, x, y, |e| !e.name.is_empty()).cloned() }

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

    /// 키보드를 받을 창을 앞에 두고, 비밀번호 칸이면 멈춘다. 무엇이 받을지 돌려준다.
    fn keyboard(&mut self, within: &Option<String>) -> R<(Hwnd, Told)> {
        let w = match within { Some(s) => self.window(s)?, None => self.me.cur.ok_or("어느 창인지 in에 적으세요")? };
        self.me.cur = Some(w);
        let aim = self.me.aim.take().filter(|a| a.hwnd == w);
        self.take_front()?;
        win::activate(w)?;
        // 뒤에서 고른 칸이면 이제 진짜로 그 칸에 초점을 둔다
        if let Some(e) = aim { self.focus_on(&e)?; }
        win::check_front(w)?;
        let to = self.uia()?.focused(w);
        if to.as_ref().is_some_and(|f| f.password) { return Err(OWN.into()); }
        Ok((w, to.map(|f| f.told).unwrap_or_default()))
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
        if s.off.is_some() || s.by.is_some() || s.sum.is_some() || s.dial { return Err("off, by, sum, dial은 아직 폰에서만 됨".into()); }
        if s.r#as.is_some() && match &s.r#in { Some(t) => self.tab_spec(t)?, None => self.me.web.cur }.is_some() { return Err(photo::NO_AS.into()); }
        if let Some(r) = self.web_step(s) { self.me.aim = None; return r; }
        for (t, right, times) in [(&s.click, false, 1), (&s.double, false, 2), (&s.right, true, 1)] {
            let Some(t) = t else { continue };
            let mut spot = self.spot(t, &s.r#in)?;
            let seen = self.photo_under(&mut spot)?;
            let name = match &seen { Ok(e) => e.name.clone(), Err(t) => t.names.first().cloned().unwrap_or_default() };
            let w = match &spot { Spot::El(e) => e.hwnd, Spot::At(w, ..) | Spot::Pic(w, _) => *w };
            match &seen { Ok(e) => self.photo_gate(&e.names, w)?, Err(t) => self.gate(t, w)? }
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
            // 밀어서 결제하는 단추도 있고, 제자리에서 끌면 누르는 것과 같다
            let seen = self.photo_under(&mut from)?;
            let w = self.locate(&from)?.0;
            match seen { Ok(e) => self.photo_gate(&e.names, w)?, Err(t) => self.gate(&t, w)? }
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
            if e.password { return Err(OWN.into()); }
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
            if into.as_ref().is_some_and(|e| e.password) { return Err(OWN.into()); }
            if let Some(r) = self.type_behind(s, into.as_ref(), text) { return r; }
            if let Some(e) = &into {
                self.target(e.hwnd);
                self.take_front()?;
                self.me.aim = None;
                if !win::title(e.hwnd).is_empty() { win::activate(e.hwnd)?; }
                self.focus_on(e)?;
                within = None;
            }
            let (w, to) = self.keyboard(&within)?;
            // 초점이 단추에 있으면 띄어쓰기와 줄바꿈이 그것을 누른다
            if to.button { self.gate(&to, w)?; }
            if text.contains(['\n', '\r']) { self.gate_lines(w, text, &to)?; win::activate(w)?; }
            if self.typed.0 != w { self.typed = (w, String::new()); }
            let chars: Vec<char> = text.chars().collect();
            // 한꺼번에 보내면 글자가 바뀌어 들어가는 앱이 있어 한 자씩 보낸다 (카카오톡)
            for (i, c) in chars.iter().enumerate() {
                if i % 8 == 0 { halted()?; win::check_front(w)?; }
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
            let (w, to) = self.keyboard(&s.r#in)?;
            let c = combo.to_lowercase();
            self.gate_key(w, combo, &to)?;
            win::activate(w)?;
            win::check_front(w)?;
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
                if t.elapsed() > limit { return Err(replay::LATE.into()); }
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
        let (t, stem) = (Instant::now(), std::path::Path::new(&path).file_stem().map(|s| format!("{}.exe", s.to_string_lossy().to_lowercase())).unwrap_or_default());
        let mut came: Option<(Hwnd, Instant)> = None;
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
            // 이미 켜져 있던 앱은 새 창 없이 있던 창이 앞에 나온다. 사용자가 스스로 창을 바꾼 것과는 가려야 한다
            let same = exe(front).to_lowercase() == stem;
            if front == 0 || !before.contains(&front) || !(same || front != user && !self.in_use()) { came = None; continue; }
            if came.is_none_or(|(w, _)| w != front) { came = Some((front, Instant::now())); }
            if came.is_some_and(|(_, at)| at.elapsed() > Duration::from_millis(if front == user { 3000 } else { 300 })) && let Some(i) = win::info(front, &procs, front) {
                self.me.cur = Some(front);
                return Ok(format!("이미 열려 있던 창 {} ({}ms)", self.win_line(&i), t.elapsed().as_millis()));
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
        assert_eq!(super::mask("카드 1234 5678 9012 3456 끝"), "카드 *** 끝");
        for t in ["3칸, 2026", "12 34 5", "2026 1 2"] { assert_eq!(super::mask(t), t); }
    }
}

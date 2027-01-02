//! 정해진 시각에 저장한 명령을 돌리거나 폰에 알린다. 일정은 `pc when`이 적고 여기서는 읽기만 한다.
//! 폰의 일은 잠금이 풀리고 홈 화면이 보일 때 시작한다. 잠금은 풀 수 없고, 쓰는 중인 앱을 가로채지 않는다.
//! `ask`면 그 시각에 폰으로 묻고 승인받은 다음 바로 시작한다.
use crate::desk::{Card, Desk};
use crate::droid::{Droid, LENT};
use crate::hand::Hand;
use crate::lane::{Lane, Lanes};
use crate::proto::{Request, Step};
use crate::saved::{self, Saved};
use crate::sheets;
use crate::win;
use crate::worker::STOP;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// 기록에 남는 부른 쪽의 이름
const WHO: &str = "clock";
/// 명령 하나를 해 보는 횟수. 저장한 명령은 이미 한 것을 건너뛰므로 다시 해도 된다
const TRIES: u32 = 2;
/// 승인하고 이만큼(초) 안에 시작하지 못하면 다시 묻는다. 잊고 있을 때 폰을 가져가지 않게
const FRESH: u32 = 600;
/// 승인한 직후(초)에는 어느 앱이 앞에 있어도 홈으로 나가 시작한다
const JUST: u32 = 30;
/// 남긴 화면을 두는 날수
const KEPT: u64 = 7;
/// 파이썬 하나가 쓰는 시간
const LONG: Duration = Duration::from_secs(300);
/// 막힌 것의 폴더 이름 끝에 붙는 글
pub const STUCK: &str = "_막힘";
/// 거절했을 때 결과에 적는 글
const NO: &str = "거절함";
/// 승인하느라 앞에 와 있는 앱
const APPROVER: &str = "io.github.gazuua.pcapprove";

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// "08:00"
    pub at: String,
    /// 매월 며칠. 없으면 매일
    #[serde(default, skip_serializing_if = "Option::is_none")] pub day: Option<u8>,
    /// 차례로 돌릴 저장한 명령. 같은 폴더의 파이썬도 된다
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub run: Vec<String>,
    /// 시작하기 전에 폰으로 물어 승인받는다
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub ask: bool,
    /// 돌리지 않고 폰에 띄울 글
    #[serde(default, skip_serializing_if = "String::is_empty")] pub say: String,
    /// 정한 때 "2026-01-31 09:00". 이보다 앞선 차례는 하지 않는다
    pub since: String,
}

/// 마지막으로 한 날과 그 결과.
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Ran { pub day: String, pub ok: bool, pub text: String }

pub type Plans = BTreeMap<String, Plan>;

fn plan_file() -> PathBuf { saved::dir().join("_when.json") }
fn ran_file() -> PathBuf { saved::dir().join("_ran.json") }

pub fn plans() -> Result<Plans, String> {
    match std::fs::read_to_string(plan_file()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Plans::new()),
        Err(e) => Err(e.to_string()),
        Ok(s) => serde_json::from_str(&s).map_err(|e| format!("{}: {e}", plan_file().display())),
    }
}

/// 돌리는 쪽이 반쯤 쓰인 것을 읽지 않게 다 쓴 다음 바꿔 놓는다.
fn put(file: PathBuf, v: &impl Serialize) -> Result<(), String> {
    let new = file.with_extension("new");
    std::fs::create_dir_all(saved::dir()).and_then(|_| saved::write(&new, &serde_json::to_vec_pretty(v)?)).and_then(|_| std::fs::rename(&new, file)).map_err(|e| e.to_string())
}

pub fn keep(p: &Plans) -> Result<(), String> { put(plan_file(), p) }

pub fn ran() -> BTreeMap<String, Ran> { std::fs::read_to_string(ran_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default() }

/// 돌리는 쪽이 보는 기록. 읽지 못하면 None이고, 깨졌으면 옆으로 치우고 새로 시작한다.
fn records() -> Option<BTreeMap<String, Ran>> {
    match std::fs::read_to_string(ran_file()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(BTreeMap::new()),
        Err(_) => None,
        Ok(s) => Some(serde_json::from_str(&s).unwrap_or_else(|_| { let _ = std::fs::rename(ran_file(), ran_file().with_extension("bad")); BTreeMap::new() })),
    }
}

/// "2026-01-31 09:00"
pub fn now() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

/// "083015"
pub fn hms() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}{:02}{:02}", t.wHour, t.wMinute, t.wSecond)
}

/// 앱의 이름이 첫 줄, 그 아래는 엔진의 답
pub const ANSWER: &str = "답.txt";

/// 일정이 돌린 명령마다 본 화면과 엔진의 답을 두는 곳. 폴더 하나가 한 번이다: `2026-01-31_0800_명령_1`
pub fn runs_dir() -> PathBuf { saved::dir().join("_runs") }

impl Plan {
    pub fn check(&self) -> Result<(), String> {
        let ok = self.at.split_once(':').is_some_and(|(h, m)| h.len() == 2 && m.len() == 2 && h.parse().is_ok_and(|h: u8| h < 24) && m.parse().is_ok_and(|m: u8| m < 60));
        if !ok { return Err("시각은 08:00 모양으로".into()); }
        if self.day.is_some_and(|d| !(1..=28).contains(&d)) { return Err("날짜는 1일부터 28일까지. 29일부터는 없는 달이 있음".into()); }
        if self.run.is_empty() == self.say.is_empty() { return Err("돌릴 명령이나 알릴 글 가운데 하나만".into()); }
        if self.ask && self.run.is_empty() { return Err("--ask는 돌릴 명령이 있을 때만".into()); }
        for n in &self.run { if script(n).is_none() { steps(n)?; } }
        Ok(())
    }

    /// 지금 할 차례면 그 날짜. `last`는 마지막으로 한 날.
    fn due(&self, now: &str, last: &str) -> Option<String> {
        let day = match self.day { Some(d) => format!("{}-{d:02}", now.get(..7)?), None => now.get(..10)?.to_string() };
        let slot = format!("{day} {}", self.at);
        (slot.as_str() <= now && slot > self.since && last < day.as_str()).then_some(day)
    }

    pub fn text(&self) -> String {
        let what = if self.say.is_empty() { self.run.join(" · ") } else { format!("알림 「{}」", self.say) };
        format!("{} {}{what}", self.time(), if self.ask { "승인받고 " } else { "" })
    }

    fn time(&self) -> String { format!("{} {}", self.day.map_or("매일".into(), |d| format!("매월 {d}일")), self.at) }
}

fn load(name: &str) -> Result<Saved, String> { Saved::load(&saved::dir().join(format!("{name}.json"))) }

fn steps(name: &str) -> Result<Vec<Step>, String> {
    let s = load(name).map_err(|_| format!("이 PC에 저장한 명령이 아님: {name}"))?;
    if !s.args.is_empty() { return Err(format!("{name}: 값을 넣어야 하는 명령은 스스로 돌릴 수 없음")); }
    s.fill(name, &[])
}

/// 단계로 적을 수 없는 일은 같은 폴더의 파이썬으로 적는다. 이름이 같으면 저장한 단계가 먼저다.
fn script(name: &str) -> Option<PathBuf> {
    let d = saved::dir();
    (!name.starts_with(['_', '.']) && !d.join(format!("{name}.json")).is_file()).then(|| d.join(format!("{name}.py"))).filter(|p| p.is_file())
}

/// 폰에서 하는 일인지. 파이썬은 폰을 가리키는 말이 적혀 있는지로 안다.
fn on_phone(name: &str) -> bool {
    match script(name) { Some(p) => std::fs::read_to_string(p).is_ok_and(|s| s.contains("\"phone\"")), None => load(name).is_ok_and(|s| s.places().iter().any(|p| p == "phone")) }
}

/// 파이썬을 돌린다. 엔진의 권한을 물려주지 않게 pc.exe를 거쳐 켠다. 잘 끝나면 마지막 줄을 `stop`의 말처럼 남기고, 안 되면 까닭만 준다.
fn launch(name: &str) -> (bool, String) {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const NO_WINDOW: u32 = 0x0800_0000;
    let Ok(exe) = std::env::current_exe().map(|e| e.with_file_name("pc.exe")) else { return (false, "pc.exe를 찾지 못함".into()) };
    let mut kid = match Command::new(exe).arg(name).env("PC_WHO", WHO).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(NO_WINDOW).spawn() {
        Ok(k) => k,
        Err(e) => return (false, format!("켜지 못함: {e}")),
    };
    fn drain(r: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || { let mut b = vec![]; if let Some(mut r) = r { let _ = r.read_to_end(&mut b); } String::from_utf8_lossy(&b).trim().to_string() })
    }
    let (out, err, t) = (drain(kid.stdout.take()), drain(kid.stderr.take()), Instant::now());
    let code = loop {
        match kid.try_wait() { Ok(Some(c)) => break c.success(), Ok(None) => {} Err(e) => return (false, e.to_string()) }
        if t.elapsed() > LONG {
            // 딸린 파이썬까지 끝낸다
            let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &kid.id().to_string()]).creation_flags(NO_WINDOW).output();
            let _ = kid.wait();
            return (false, format!("{}분이 지나 멈춤", LONG.as_secs() / 60));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    if code { return (true, match out.lines().last() { Some(l) => format!("{out}\n1{}{l}", saved::ENDED), None => out }); }
    (false, reason(&err))
}

/// 파이썬이 남긴 오류에서 까닭만.
fn reason(err: &str) -> String {
    match err.split_once("PcError: ") {
        Some((_, r)) => r.trim().into(),
        None if err.contains("Traceback") => err.lines().last().unwrap_or_default().trim().into(),
        None => err.trim().into(),
    }
}

/// 이번 차례에 어디까지 했는지. 엔진이 꺼지면 잊고 처음부터 한다.
/// `asked`는 기다리는 승인의 번호, `yes`는 승인받은 때. `notes`는 명령이 `stop`으로 남긴 말, `ours`는 우리가 폰을 놓은 때. `lent`는 사용자가 「폰 쓰기」를 눌러 돌려받기를 기다리는 중.
struct Turn { day: String, left: Vec<String>, done: usize, bad: Vec<String>, tried: u32, after: Instant, secs: f64, why: String, stuck: String, held: Option<Instant>, told: bool, asked: String, yes: Option<Instant>, notes: Vec<String>, ours: Option<Instant>, lent: bool }

/// 엔진이 켜져 있는 동안 기억하는 것.
#[derive(Default)]
struct Mem {
    turns: HashMap<String, Turn>,
    /// 마지막으로 한 날. 파일에 적지 못해도 같은 일을 두 번 하지 않게
    done: HashMap<String, String>,
    /// 일정을 이어서 못 읽은 횟수
    lost: u32,
}

/// 못 시작하는 까닭이 어떻게 풀리는지: 기다리면, 폰이 깨면, 사용자가 손대야, 「PC 이어서」를 누르면.
#[derive(PartialEq)]
enum Wait { Soon, Asleep, You, Lent }

/// `unit`은 기다리는 시간의 잣대. 시험에서만 줄인다.
pub struct Clock { pub lanes: Arc<Lanes>, pub desk: Arc<Desk>, pub droid: Arc<Droid>, pub hand: Arc<Hand>, pub unit: Duration }

impl Clock {
    pub fn serve(self) {
        let mut mem = Mem::default();
        loop {
            // 할 때가 됐는데 폰이 자고 있으면 천천히 본다. 볼 때마다 폰의 통신이 깬다
            let asleep = self.tick(&mut mem);
            self.desk.nap(self.unit * if asleep { 30 } else { 5 });
        }
    }

    fn tick(&self, mem: &mut Mem) -> bool {
        // 고치는 중이라 못 읽으면 다음에. 계속 못 읽으면 모든 일정이 멈춘 것이니 한 번 알린다
        let plans = match plans() {
            Ok(p) => { mem.lost = 0; p }
            Err(e) => { mem.lost += 1; if mem.lost == 36 { self.desk.tell("일정", &format!("읽지 못해 모두 멈춤: {e}"), false); } return false }
        };
        let Some(ran) = records() else { return false };
        let (now, mut asleep) = (now(), false);
        let last = |n: &String| ran.get(n).map_or("", |r| &r.day).max(mem.done.get(n).map_or("", |d| d));
        let due: BTreeMap<&String, String> = plans.iter().filter_map(|(n, p)| Some((n, p.due(&now, last(n))?))).collect();
        for (code, yes) in self.desk.said() {
            let Some(name) = mem.turns.iter().find(|(_, t)| t.asked == code).map(|(n, _)| n.clone()) else { continue };
            let Some(mut t) = mem.turns.remove(&name) else { continue };
            t.asked.clear();
            if yes {
                (t.yes, t.held, t.told) = (Some(Instant::now()), None, false);
                mem.turns.insert(name, t);
            } else {
                t.bad.push(NO.into());
                self.end(mem, &name, t);
            }
        }
        // 그날이 다 가도록 못 한 것. 일정을 지웠으면 그냥 잊는다
        let gone: Vec<String> = mem.turns.iter().filter(|(n, t)| due.get(n) != Some(&t.day)).map(|(n, _)| n.clone()).collect();
        for n in gone {
            let Some(mut t) = mem.turns.remove(&n) else { continue };
            if let Some(c) = self.desk.take(&t.asked) { self.desk.done(c, "취소", false, "일정이 바뀌거나 날이 지남".into()); }
            if !plans.contains_key(&n) { continue; }
            t.bad.push(format!("못 함: {}", t.why));
            self.end(mem, &n, t);
        }
        for (name, day) in &due {
            // 방금 거절한 것
            if mem.done.get(*name) == Some(day) { continue; }
            let p = &plans[*name];
            let t = mem.turns.entry((*name).clone()).or_insert_with(|| Turn { day: day.clone(), left: p.run.clone(), done: 0, bad: vec![], tried: 0, after: Instant::now(), secs: 0.0, why: String::new(), stuck: String::new(), held: None, told: false, asked: String::new(), yes: None, notes: vec![], ours: None, lent: false });
            if Instant::now() < t.after { continue; }
            if t.lent {
                let v = self.droid.try_call("state", serde_json::json!({}), Duration::from_secs(4)).and_then(Result::ok).map(|(v, _)| v);
                if v.as_ref().is_none_or(|v| v["lent"] == true) { asleep |= v.is_none_or(|v| v["off"] == true); continue; }
                // 「PC 이어서」를 누른 것이 시작해도 된다는 말이다. 승인도 홈 화면도 다시 기다리지 않는다
                (t.lent, t.yes) = (false, Some(Instant::now()));
            }
            if p.say.is_empty() {
                if p.ask && t.yes.is_none_or(|at| at.elapsed() > self.unit * FRESH) {
                    if t.asked.is_empty() {
                        let c = Card::new(Lane::Clock, &format!("{name} 시작"), &p.time(), &t.left, 0);
                        t.asked = c.code.clone();
                        self.desk.open(c);
                    }
                    t.why = "승인받지 못함".into();
                    continue;
                }
                let phone = t.left.iter().any(|n| on_phone(n));
                if let Err((e, wait)) = self.ready(phone, t.yes, t.ours) {
                    asleep |= wait == Wait::Asleep;
                    t.lent = wait == Wait::Lent;
                    // 그냥 두면 온종일 못 할 일이다. 다음 날 「못 함」으로 알면 늦다
                    if wait != Wait::You { t.held = None; }
                    // 승인한 사람은 바로 시작할 줄 안다
                    else if !t.told && t.held.get_or_insert_with(Instant::now).elapsed() >= self.unit * if p.ask { 0 } else { 300 } { t.told = true; self.desk.tell(name, &format!("시작하지 못하고 기다림: {e}"), false); }
                    t.why = e;
                    continue;
                }
                let at = Instant::now();
                if phone && p.ask { self.lanes.handle(WHO, Request::Do { steps: vec![Step { key: Some("home".into()), r#in: Some("phone".into()), ..Step::default() }], brief: true }); }
                if phone { self.lanes.handle(WHO, Request::Tidy { start: true }); }
                let over = self.go(t);
                if phone { (t.stuck, t.ours) = (self.leave(), Some(Instant::now())); }
                t.secs += at.elapsed().as_secs_f64();
                if !over {
                    // 승인한 김에 바로 한 번 더 한다. 나중에 불쑥 폰을 가져가지 않게
                    if p.ask { (t.after, t.yes) = (Instant::now(), Some(Instant::now())); }
                    continue;
                }
            }
            if let Some(t) = mem.turns.remove(*name) { if p.say.is_empty() { self.end(mem, name, t) } else { self.close(mem, name, t.day, "완료", p.say.clone()) } }
        }
        asleep
    }

    /// 지금 시작해도 되는지. 안 되면 까닭과, 무엇을 기다려야 하는지. `yes`는 승인받은 때. `ours`는 이번 차례에 우리가 폰을 놓은 때. 그 뒤로 아무도 안 썼으면 폰을 쓰던 것은 우리라 쉬기를 기다리지 않는다.
    fn ready(&self, phone: bool, yes: Option<Instant>, ours: Option<Instant>) -> Result<(), (String, Wait)> {
        let no = |t: &str| Err((t.to_string(), Wait::Soon));
        let you = |t: &str| Err((t.to_string(), Wait::You));
        if STOP.load(Ordering::SeqCst) { return you("엔진이 정지돼 있음"); }
        if self.hand.busy() { return no("원격 화면을 쓰는 중"); }
        // 기다리던 승인은 같은 곳에서 다른 조작을 하면 취소된다
        if self.desk.asking(if phone { Lane::Phone } else { Lane::Pc }) { return you("다른 승인을 기다리는 중"); }
        if !phone { return if win::locked() { no("PC가 잠겨 있음") } else { Ok(()) }; }
        let idle = self.droid.idle();
        if idle < self.unit * 60 && ours.is_none_or(|at| idle < at.elapsed()) { return no("폰에서 다른 일을 하는 중"); }
        let v = match self.droid.try_call("state", serde_json::json!({}), Duration::from_secs(4)) {
            None => return no("폰에서 다른 일을 하는 중"),
            Some(Err(_)) => return Err(("폰이 연결돼 있지 않음".into(), Wait::Asleep)),
            Some(Ok((v, _))) => v,
        };
        if v["locked"] == true || v["off"] == true { return Err(("폰이 잠겨 있음".into(), Wait::Asleep)); }
        if v["paused"] == true { return you("폰에서 조작을 멈춰 둠"); }
        if v["lent"] == true { return Err((LENT.into(), Wait::Lent)); }
        let front = v["pkg"].as_str().unwrap_or("");
        let given = yes.is_some_and(|at| front == APPROVER || at.elapsed() < self.unit * JUST);
        if !given && !front.contains("launcher") { return no("폰을 쓰는 중"); }
        Ok(())
    }

    /// 남은 명령을 차례로. 끝까지 갔으면 true, 나중에 이어서 할 것이면 false.
    fn go(&self, t: &mut Turn) -> bool {
        while let Some(name) = t.left.first().cloned() {
            let (at, from, py) = (now(), Instant::now(), script(&name).is_some());
            self.droid.film();
            let did = if py { Ok(launch(&name)) } else { steps(&name).map(|steps| { let r = self.lanes.handle(WHO, Request::Do { steps, brief: false }).0; (r.ok, r.text) }) };
            let r = did.and_then(|(ok, text)| {
                saved::note(&name, from.elapsed().as_secs_f64(), ok, &text);
                self.keep(&name, &format!("{}_{name}_{}{}", at.replace(':', "").replace(' ', "_"), t.tried + 1, if ok { "" } else { STUCK }), &text);
                if ok { Ok(saved::ended(&text).map(str::to_string)) } else { Err(text) }
            });
            let e = match r {
                Err(e) => e,
                Ok(end) => {
                    // stop은 사용자가 봐야 할 것이라 나머지가 끝나기를 기다리지 않고 알린다. 파이썬의 말은 한 일이라 끝에 함께 적는다
                    if let Some(w) = end { if !py { self.desk.tell(&name, &w, false); } t.notes.push(format!("{name}: {w}")); }
                    t.left.remove(0);
                    (t.done, t.tried) = (t.done + 1, 0);
                    continue;
                }
            };
            t.why = format!("{name}: {}", saved::stuck(&e).1);
            // 잠깐 가져간 것이라 안 된 것으로 치지 않고, 돌려받으면 이 명령부터 다시 한다
            if crate::droid::lent(&e) {
                (t.why, t.lent) = (LENT.into(), true);
                return false;
            }
            // 사용자가 멈췄거나 승인을 기다리면 이번에는 거기까지다
            let (ask, stop) = (e.contains("승인 필요 ["), crate::droid::paused(&e));
            if ask || stop {
                t.bad.push(format!("{name}: {}", if ask { "승인을 기다림" } else { "폰에서 멈춤" }));
                t.left.remove(0);
                if !t.left.is_empty() { t.bad.push(format!("안 한 것 {}", t.left.join(" · "))); }
                return true;
            }
            t.tried += 1;
            t.after = Instant::now() + self.unit * 600;
            if t.tried >= TRIES {
                t.bad.push(t.why.clone());
                t.left.remove(0);
                (t.tried, t.after) = (0, Instant::now());
            }
            return t.left.is_empty();
        }
        true
    }

    /// 본 화면과 엔진의 답을 이 PC에만 며칠 둔다. 끝나면 앱을 닫아 다시 볼 수 없고, 됐다고 끝난 것도 덜 한 것일 수 있다.
    fn keep(&self, name: &str, run: &str, text: &str) {
        let (reel, all) = (self.droid.reel(), runs_dir());
        for f in std::fs::read_dir(&all).into_iter().flatten().flatten() {
            let old = f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|t| t > Duration::from_secs(KEPT * 24 * 3600)));
            if old { let _ = if f.path().is_dir() { std::fs::remove_dir_all(f.path()) } else { std::fs::remove_file(f.path()) }; }
        }
        let dir = all.join(run);
        if std::fs::create_dir_all(&dir).is_err() { return; }
        let app = self.droid.opened();
        let _ = std::fs::write(dir.join(ANSWER), format!("{app}\n{text}"));
        let mut n = 0;
        for (i, (hms, jpg)) in reel.iter().enumerate() {
            n = if i > 0 && reel[i - 1].0 == *hms { n + 1 } else { 0 };
            let _ = std::fs::write(dir.join(if n > 0 { format!("{hms}_{n}.jpg") } else { format!("{hms}.jpg") }), jpg);
        }
        // 요소를 알려 주는 앱은 찍지 않고 읽는다. 사용자가 보던 앱이거나 멈춘 폰이면 찍지 않는다
        let phone = on_phone(name);
        let ours = |v: serde_json::Value| v["paused"] != true && v["lent"] != true && v["pkg"].as_str().is_some_and(|p| !p.is_empty() && p == app);
        if !reel.is_empty() || !phone || !self.droid.call("state", serde_json::json!({}), Duration::from_secs(4)).is_ok_and(|(v, _)| ours(v)) { return; }
        let (r, jpg) = self.lanes.handle(WHO, Request::Shot { window: "phone".into(), max: None });
        if r.ok && !jpg.is_empty() { let _ = std::fs::write(dir.join(format!("{}.jpg", hms())), &jpg); }
    }

    /// 끝나면 이번에 새로 뜬 앱을 닫고 홈으로. 승인을 기다리거나, 그사이 사용자가 다른 앱으로 갔으면 그대로 둔다. 돌려주는 것은 못 닫은 까닭.
    fn leave(&self) -> String {
        let here = |v: serde_json::Value| v["lent"] != true && v["pkg"].as_str().is_some_and(|p| p.contains("launcher") || !p.is_empty() && p == self.droid.opened());
        if self.desk.asking(Lane::Phone) || !self.droid.call("state", serde_json::json!({}), Duration::from_secs(4)).is_ok_and(|(v, _)| here(v)) { return String::new(); }
        let r = self.lanes.handle(WHO, Request::Tidy { start: false }).0;
        if !r.ok { return format!("앱을 닫지 못함: {}", r.text); }
        r.text.find("못 닫음").map_or(String::new(), |i| r.text[i..].lines().next().unwrap_or("").into())
    }

    fn end(&self, mem: &mut Mem, name: &str, t: Turn) {
        let ok = t.bad.is_empty();
        let text = if ok { format!("{}개 됨 ({:.0}초)", t.done, t.secs) } else { format!("{}{}", if t.done > 0 { format!("{}개 됨 · ", t.done) } else { String::new() }, t.bad.join(" · ")) };
        let text = std::iter::once(text).chain(t.notes).chain(Some(t.stuck).filter(|s| !s.is_empty())).collect::<Vec<_>>().join(" · ");
        self.close(mem, name, t.day, if ok { "완료" } else if t.bad.last().is_some_and(|b| b == NO) { "거절" } else { "다시 확인" }, text);
    }

    /// 결과를 알리고 적는다. 사용자가 거절한 것은 적기만 한다.
    fn close(&self, mem: &mut Mem, name: &str, day: String, end: &str, text: String) {
        let ok = end == "완료";
        if end != "거절" { self.desk.tell(name, &text, ok); }
        mem.done.insert(name.into(), day.clone());
        // 지난 것도 이 PC에만 쌓아 둔다
        let row = [name, end, &text].map(|s| s.into());
        // 백신이나 백업이 잠깐 잡고 있을 수 있다. 못 읽은 채로 쓰면 다른 일정의 기록이 지워진다
        for _ in 0..5 {
            if let Some(mut m) = records() {
                m.insert(name.into(), Ran { day: day.clone(), ok, text: text.clone() });
                if put(ran_file(), &m).is_ok() { break; }
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = sheets::add(sheets::RUNS, sheets::More { cols: ["이름", "상태", "결과"].map(String::from).into(), rows: vec![row.into()] });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 엔진은 폰 앱이 돌려준 글을 보고 갈린다. 앱에서 글을 고치면 여기서 알게.
    #[test]
    fn the_phone_app_still_says_these() {
        let app = include_str!("../../phone/ctl/src/main/kotlin/io/github/gazuua/pcphone/Hands.kt");
        for t in ["사용자가 폰에서 멈춤", LENT, "화면을 찍지 못함 ($why)", "사라짐"] { assert!(app.contains(t), "{t}"); }
    }

    #[test]
    fn why_a_script_stopped() {
        for (err, want) in [
            ("장부와 다름", "장부와 다름"),
            ("Traceback (most recent call last):\n  File \"a.py\", line 3\n_pc.PcError: 1 open: a\n2 click 실패: text \"b\" 없음", "1 open: a\n2 click 실패: text \"b\" 없음"),
            ("Traceback (most recent call last):\n  File \"a.py\", line 3\nKeyError: 'a'", "KeyError: 'a'"),
        ] { assert_eq!(reason(err), want); }
    }

    fn plan(at: &str, day: Option<u8>) -> Plan { Plan { at: at.into(), day, say: "a".into(), since: "2026-01-10 09:00".into(), ..Plan::default() } }

    #[test]
    fn once_a_day_after_the_time() {
        let p = plan("08:00", None);
        for (now, last, want) in [
            ("2026-01-10 09:30", "", None), // 정한 날의 지나간 시각은 하지 않는다
            ("2026-01-11 07:59", "", None),
            ("2026-01-11 08:00", "", Some("2026-01-11")),
            ("2026-01-11 23:59", "2026-01-10", Some("2026-01-11")),
            ("2026-01-11 23:59", "2026-01-11", None),
            ("2026-01-12 07:00", "2026-01-10", None), // 어제 것을 새벽에 하지 않는다
        ] { assert_eq!(p.due(now, last).as_deref(), want, "{now} {last}"); }
        assert_eq!(plan("10:00", None).due("2026-01-10 10:00", "").as_deref(), Some("2026-01-10"));
    }

    #[test]
    fn once_a_month_even_if_late() {
        let p = plan("08:00", Some(5));
        for (now, last, want) in [
            ("2026-01-20 09:00", "", None),
            ("2026-02-04 09:00", "", None),
            ("2026-02-05 08:00", "", Some("2026-02-05")),
            ("2026-02-09 07:00", "", Some("2026-02-05")), // PC가 꺼져 있던 날이면 켠 뒤에
            ("2026-02-09 07:00", "2026-02-05", None),
            ("2026-03-05 08:01", "2026-02-05", Some("2026-03-05")),
        ] { assert_eq!(p.due(now, last).as_deref(), want, "{now} {last}"); }
    }

    #[test]
    fn plans_are_checked() {
        assert!(plan("08:00", Some(28)).check().is_ok());
        assert!(Plan { ask: true, ..plan("08:00", None) }.check().is_err(), "알리기만 하는 것은 물을 것이 없다");
        // 전에 적어 둔 일정은 묻지 않고 시작한다
        assert!(!serde_json::from_str::<Plan>(r#"{"at":"08:00","run":["a"],"since":""}"#).unwrap().ask);
        assert_eq!(Plan { ask: true, say: String::new(), run: vec!["가".into(), "나".into()], ..plan("08:00", None) }.text(), "매일 08:00 승인받고 가 · 나");
        for p in [plan("8:00", None), plan("24:00", None), plan("08:60", None), plan("", None), plan("08:00", Some(0)), plan("08:00", Some(29)),
            Plan { say: String::new(), ..plan("08:00", None) }, Plan { run: vec!["없는 명령".into()], say: String::new(), ..plan("08:00", None) }] { assert!(p.check().is_err(), "{p:?}"); }
    }
}

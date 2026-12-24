//! 정해진 시각에 저장한 명령을 돌리거나 폰에 알린다. 일정은 `pc when`이 적고 여기서는 읽기만 한다.
//! 폰의 일은 잠금이 풀리고 홈 화면이 보일 때 시작한다. 잠금은 풀 수 없고, 쓰는 중인 앱을 가로채지 않는다.
use crate::desk::Desk;
use crate::droid::Droid;
use crate::hand::Hand;
use crate::lane::{Lane, Lanes};
use crate::proto::{Request, Step};
use crate::saved::{self, Saved};
use crate::win;
use crate::worker::STOP;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// 기록에 남는 부른 쪽의 이름
const WHO: &str = "clock";
/// 명령 하나를 해 보는 횟수. 저장한 명령은 이미 한 것을 건너뛰므로 다시 해도 된다
const TRIES: u32 = 2;

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// "08:00"
    pub at: String,
    /// 매월 며칠. 없으면 매일
    #[serde(default, skip_serializing_if = "Option::is_none")] pub day: Option<u8>,
    /// 차례로 돌릴 저장한 명령
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub run: Vec<String>,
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
    std::fs::create_dir_all(saved::dir()).and_then(|_| std::fs::write(&new, serde_json::to_vec_pretty(v)?)).and_then(|_| std::fs::rename(&new, file)).map_err(|e| e.to_string())
}

pub fn keep(p: &Plans) -> Result<(), String> { put(plan_file(), p) }

pub fn ran() -> BTreeMap<String, Ran> { std::fs::read_to_string(ran_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default() }

/// "2026-01-31 09:00"
pub fn now() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

impl Plan {
    pub fn check(&self) -> Result<(), String> {
        let ok = self.at.split_once(':').is_some_and(|(h, m)| h.len() == 2 && m.len() == 2 && h.parse().is_ok_and(|h: u8| h < 24) && m.parse().is_ok_and(|m: u8| m < 60));
        if !ok { return Err("시각은 08:00 모양으로".into()); }
        if self.day.is_some_and(|d| !(1..=28).contains(&d)) { return Err("날짜는 1일부터 28일까지. 29일부터는 없는 달이 있음".into()); }
        if self.run.is_empty() == self.say.is_empty() { return Err("돌릴 명령이나 알릴 글 가운데 하나만".into()); }
        for n in &self.run { steps(n)?; }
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
        format!("{} {} {what}", self.day.map_or("매일".into(), |d| format!("매월 {d}일")), self.at)
    }
}

fn load(name: &str) -> Result<Saved, String> { Saved::load(&saved::dir().join(format!("{name}.json"))) }

fn steps(name: &str) -> Result<Vec<Step>, String> {
    let s = load(name).map_err(|_| format!("이 PC에 저장한 명령이 아님: {name}"))?;
    if !s.args.is_empty() { return Err(format!("{name}: 값을 넣어야 하는 명령은 스스로 돌릴 수 없음")); }
    s.fill(name, &[])
}

/// 엔진의 답에서 까닭만. 화면의 글은 빼고 짧게.
fn why(text: &str) -> String {
    let l = text.lines().find_map(|l| l.split_once(" 실패: ").map(|(_, r)| r)).or(text.lines().next()).unwrap_or_default();
    let l = l.split(". 비슷한 것").next().unwrap_or(l);
    if l.chars().count() > 70 { l.chars().take(69).chain(['…']).collect() } else { l.into() }
}

/// 이번 차례에 어디까지 했는지. 엔진이 꺼지면 잊고 처음부터 한다.
struct Turn { day: String, left: Vec<String>, done: usize, bad: Vec<String>, tried: u32, after: Instant, secs: f64, why: String, stuck: String }

/// `unit`은 기다리는 시간의 잣대. 시험에서만 줄인다.
pub struct Clock { pub lanes: Arc<Lanes>, pub desk: Arc<Desk>, pub droid: Arc<Droid>, pub hand: Arc<Hand>, pub unit: Duration }

impl Clock {
    pub fn serve(self) {
        let mut turns: HashMap<String, Turn> = HashMap::new();
        loop {
            // 할 때가 됐는데 폰이 자고 있으면 천천히 본다. 볼 때마다 폰의 통신이 깬다
            let asleep = self.tick(&mut turns);
            std::thread::sleep(self.unit * if asleep { 30 } else { 5 });
        }
    }

    fn tick(&self, turns: &mut HashMap<String, Turn>) -> bool {
        // 고치는 중이라 못 읽으면 다음에
        let Ok(plans) = plans() else { return false };
        let (now, ran, mut asleep) = (now(), ran(), false);
        let due: BTreeMap<&String, String> = plans.iter().filter_map(|(n, p)| Some((n, p.due(&now, ran.get(n).map_or("", |r| &r.day))?))).collect();
        // 그날이 다 가도록 못 한 것. 일정을 지웠으면 그냥 잊는다
        let gone: Vec<String> = turns.iter().filter(|(n, t)| due.get(n) != Some(&t.day)).map(|(n, _)| n.clone()).collect();
        for n in gone {
            let Some(mut t) = turns.remove(&n) else { continue };
            if !plans.contains_key(&n) { continue; }
            t.bad.push(format!("못 함: {}", t.why));
            self.end(&n, t);
        }
        for (name, day) in &due {
            let p = &plans[*name];
            let t = turns.entry((*name).clone()).or_insert_with(|| Turn { day: day.clone(), left: p.run.clone(), done: 0, bad: vec![], tried: 0, after: Instant::now(), secs: 0.0, why: String::new(), stuck: String::new() });
            if Instant::now() < t.after { continue; }
            if p.say.is_empty() {
                let phone = t.left.iter().any(|n| load(n).is_ok_and(|s| s.places().iter().any(|p| p == "phone")));
                if let Err((e, sleeps)) = self.ready(phone) { t.why = e; asleep |= sleeps; continue; }
                let at = Instant::now();
                if phone { self.lanes.handle(WHO, Request::Tidy { start: true }); }
                let over = self.go(t);
                if phone { t.stuck = self.leave(); }
                t.secs += at.elapsed().as_secs_f64();
                if !over { continue; }
            }
            if let Some(t) = turns.remove(*name) { if p.say.is_empty() { self.end(name, t) } else { self.close(name, t.day, true, p.say.clone()) } }
        }
        asleep
    }

    /// 지금 시작해도 되는지. 안 되면 까닭과, 폰이 자고 있는지.
    fn ready(&self, phone: bool) -> Result<(), (String, bool)> {
        let no = |t: &str| Err((t.to_string(), false));
        if STOP.load(Ordering::SeqCst) { return no("엔진이 정지돼 있음"); }
        if self.hand.busy() { return no("원격 화면을 쓰는 중"); }
        if !phone { return if win::locked() { no("PC가 잠겨 있음") } else { Ok(()) }; }
        // 기다리던 승인은 다른 조작을 하면 취소된다
        if self.desk.asking(Lane::Phone) { return no("폰에서 다른 승인을 기다리는 중"); }
        if self.droid.idle() < self.unit * 60 { return no("폰에서 다른 일을 하는 중"); }
        let v = match self.droid.try_call("state", serde_json::json!({}), Duration::from_secs(4)) {
            None => return no("폰에서 다른 일을 하는 중"),
            Some(Err(_)) => return Err(("폰이 연결돼 있지 않음".into(), true)),
            Some(Ok((v, _))) => v,
        };
        if v["locked"] == true || v["off"] == true { return Err(("폰이 잠겨 있음".into(), true)); }
        if v["paused"] == true { return no("폰에서 조작을 멈춰 둠"); }
        if !v["pkg"].as_str().unwrap_or("").contains("launcher") { return no("폰을 쓰는 중"); }
        Ok(())
    }

    /// 남은 명령을 차례로. 끝까지 갔으면 true, 나중에 이어서 할 것이면 false.
    fn go(&self, t: &mut Turn) -> bool {
        while let Some(name) = t.left.first().cloned() {
            let r = steps(&name).and_then(|steps| { let r = self.lanes.handle(WHO, Request::Do { steps }).0; if r.ok { Ok(()) } else { Err(r.text) } });
            let Err(e) = r else {
                saved::mark_used(&name);
                t.left.remove(0);
                (t.done, t.tried) = (t.done + 1, 0);
                continue;
            };
            t.why = format!("{name}: {}", why(&e));
            // 사용자가 멈췄거나 승인을 기다리면 이번에는 거기까지다
            let (ask, stop) = (e.contains("승인 필요 ["), e.contains("사용자가 폰에서 멈춤"));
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

    /// 끝나면 이번에 새로 뜬 앱을 닫고 홈으로. 승인을 기다리거나, 그사이 사용자가 다른 앱으로 갔으면 그대로 둔다. 돌려주는 것은 못 닫은 까닭.
    fn leave(&self) -> String {
        let here = |v: serde_json::Value| v["pkg"].as_str().is_some_and(|p| p.contains("launcher") || !p.is_empty() && p == self.droid.opened());
        if self.desk.asking(Lane::Phone) || !self.droid.call("state", serde_json::json!({}), Duration::from_secs(4)).is_ok_and(|(v, _)| here(v)) { return String::new(); }
        let r = self.lanes.handle(WHO, Request::Tidy { start: false }).0;
        if !r.ok { return format!("앱을 닫지 못함: {}", r.text); }
        r.text.find("못 닫음").map_or(String::new(), |i| r.text[i..].lines().next().unwrap_or("").into())
    }

    fn end(&self, name: &str, t: Turn) {
        let ok = t.bad.is_empty();
        let text = if ok { format!("{}개 됨 ({:.0}초)", t.done, t.secs) } else { format!("{}{}", if t.done > 0 { format!("{}개 됨 · ", t.done) } else { String::new() }, t.bad.join(" · ")) };
        let text = if t.stuck.is_empty() { text } else { format!("{text} · {}", t.stuck) };
        self.close(name, t.day, ok, text);
    }

    fn close(&self, name: &str, day: String, ok: bool, text: String) {
        self.desk.tell(name, &text, ok);
        let mut m = ran();
        m.insert(name.into(), Ran { day, ok, text });
        let _ = put(ran_file(), &m);
        // 지난 것도 이 PC에만 쌓아 둔다
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(saved::dir().join("_log.txt")) { let _ = writeln!(f, "{} {name}: {}", now(), m[name].text); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for p in [plan("8:00", None), plan("24:00", None), plan("08:60", None), plan("", None), plan("08:00", Some(0)), plan("08:00", Some(29)),
            Plan { say: String::new(), ..plan("08:00", None) }, Plan { run: vec!["없는 명령".into()], say: String::new(), ..plan("08:00", None) }] { assert!(p.check().is_err(), "{p:?}"); }
    }

    #[test]
    fn only_the_reason_is_told() {
        assert_eq!(why("1 open: phone \"가게\"\n2 click 실패: text \"a\" 없음. 비슷한 것: \"b\"\n남은 1개는 실행하지 않음\np1 text \"잔액\""), "text \"a\" 없음");
        assert_eq!(why("조작할 폰이 등록돼 있지 않음"), "조작할 폰이 등록돼 있지 않음");
        assert_eq!(why(&format!("1 a 실패: {}", "가".repeat(100))).chars().count(), 70);
    }
}

//! 되풀이. 정해 둔 화면에서만 누르고, 그 화면이 아니면 돌아오거나 거기서 멈춘다.
use super::*;
use crate::lane;
use crate::proto::Lines;

/// 되풀이 하나에 쓰는 시간
const LONG: Duration = Duration::from_secs(300);
/// 적지 않았을 때의 바퀴 수
const ROUNDS: u32 = 10;
/// 단추 하나를 한 번에 누르는 수. 넘으면 닫는 단추가 아니다
const SHUTS: u32 = 3;
/// 단추마다 누른 수
type Shut = HashMap<String, u32>;
/// `not_on`의 화면이 이만큼 그대로면 넘어가는 중이 아니라 거기 있는 것이다
const LOST: Duration = Duration::from_millis(1200);

/// `each`로 누른 것 하나.
pub(super) struct Done { pub names: Vec<String>, pub y: i32, /** 돌아와 보니 그 단추가 없어졌다. 이름이 같은 것이 또 있으면 다른 것이다 */ pub over: bool }

fn first(l: &Option<Lines>) -> String { l.as_ref().and_then(|l| l.all().first().cloned()).unwrap_or_default() }

impl Worker {
    /// 멈췄을 때도 그때까지 누른 것을 알린다.
    pub(super) fn repeat(&mut self, s: &Step) -> R<String> {
        let mut done = vec![];
        self.rounds(s, &mut done).map_err(|e| if done.is_empty() { e } else { format!("{e}. 그 전에 누른 것 {}", tally(&done, "").trim_end_matches(". ")) })
    }

    /// `done`에는 나온 것 하나마다 그 옆의 글까지 적는다. 두 번 누르지 않는다.
    fn rounds(&mut self, s: &Step, done: &mut Vec<Done>) -> R<String> {
        let inner = s.repeat.as_deref().unwrap_or_default();
        if inner.iter().chain(s.via.iter().flatten()).any(|q| lane::place(q).is_some_and(|l| l != self.lane)) { return Err("repeat 안에는 PC나 폰 가운데 한쪽의 단계만 적으세요".into()); }
        if s.each.is_some() && self.lane != Lane::Phone { return Err("each는 아직 폰에서만 됨".into()); }
        let (t, max) = (Instant::now(), s.max.unwrap_or(ROUNDS));
        let home = if self.lane == Lane::Phone { self.droid_app()? } else { String::new() };
        for n in 0..=max {
            halted()?;
            if t.elapsed() > LONG { return Err(format!("{}분이 지나 멈춤. {n}번 함", LONG.as_secs() / 60)); }
            // 끝난 화면에는 on이 없을 수 있으니 먼저 본다
            if let Some(u) = &s.until && self.appears(s, u, if n == 0 { 0 } else { s.wait.unwrap_or(3000) })? { return Ok(format!("{n}번 하고 끝남")); }
            self.arrive(s, &home, n > 0)?;
            if n == max { break; }
            if let Some(spec) = &s.each {
                let Some(name) = self.droid_next(s, spec, &home, done)? else { return Ok(tally(done, "더 없음")) };
                self.record("click", &Ok(format!("{}바퀴 {name}", n + 1)));
            }
            for (i, q) in inner.iter().enumerate() {
                let r = halted().and_then(|_| if i == 0 && s.each.is_none() { self.uncovered(s, q) } else { self.guarded(q) });
                self.record(q.verbs().first().unwrap_or(&"?"), &r);
                if let Err(e) = r { return Err(format!("{}바퀴 {}번째 단계: {}", n + 1, i + 1, self.no_ask(e))); }
            }
        }
        match &s.until {
            Some(_) => Err(format!("{max}번 해도 {}이(가) 나타나지 않음", first(&s.until))),
            None if s.each.is_some() => Ok(tally(done, "max까지만 함")),
            None => Ok(format!("{max}번")),
        }
    }

    /// 바퀴의 첫 단계. 누를 것을 찾는 동안 늦게 뜬 창이 가리면 닫고 다시 찾는다.
    /// 뒤의 단계와 `each`의 단계는 들어간 페이지에서 하는 것이라 닫지 않는다.
    fn uncovered(&mut self, s: &Step, q: &Step) -> R<String> {
        if s.clear.is_none() || q.unless.is_some() { return self.guarded(q); }
        let q = Step { unless: s.clear.clone(), ..q.clone() };
        let mut shut = Shut::new();
        loop {
            let r = self.guarded(&q)?;
            if r != replay::HERE { return Ok(r); }
            self.clear(s, &mut shut)?;
        }
    }

    /// 되풀이 안에서는 승인을 기다렸다 이어 가지 않는다. 처음부터 다시 돌면 이미 누른 것을 또 누를 수 있다.
    fn no_ask(&mut self, e: String) -> String {
        match self.wanted.take() { Some(c) => format!("승인이 필요한 \"{}\" 앞에서 멈춤. repeat 밖에서 따로 하세요", c.what), None => e }
    }

    /// 뜬 창을 닫고, `on`의 화면인지 본다. `left`면 누르고 나갔다 온 것이라 스스로 돌아온다.
    fn arrive(&mut self, s: &Step, home: &str, left: bool) -> R<()> {
        let Some(on) = &s.on else { return self.clear(s, &mut Shut::new()).map(|_| ()) };
        let (mut wait, mut why, mut shut) = (if left { 0 } else { 3000 }, None, Shut::new());
        for tries in 0..=3 {
            let t = Instant::now();
            // 목록을 벗어난 것을 본 때
            let mut out: Option<Instant> = None;
            loop {
                halted()?;
                if s.not_on.as_ref().is_some_and(|l| self.any_now(l, &s.r#in).unwrap_or(false)) { out.get_or_insert_with(Instant::now); } else { out = None; }
                // 화면이 넘어가는 중에는 읽지 못할 수 있다
                let here = out.is_none() && self.any_there(on, &s.r#in).unwrap_or_else(|e| { why = Some(e); false });
                // 나갔다 왔으면 돌아온 것이 보일 때만 닫는다. 들어간 곳에도 같은 말의 단추가 있을 수 있다
                let closed = (here || !left) && self.clear(s, &mut shut)?;
                if here && !closed { return Ok(()); }
                if t.elapsed() >= Duration::from_millis(wait) || out.is_some_and(|t| t.elapsed() >= LOST) { break; }
                sleep(120);
            }
            if !left || tries == 3 || self.lane != Lane::Phone { break; }
            // 한 걸음 돌아왔는데도 아니면 앱의 앞쪽 화면까지 나온 것일 수 있다. 거기서 또 「뒤로」를 누르면 앱에서 나간다
            if tries == 0 && out.is_none() || !self.via(s)? { self.droid_back(home)?; }
            wait = 4000;
        }
        Err(format!("{} 화면이 아니라서 누르지 않고 멈춤{}", first(&s.on), why.map(|e| format!(". {e}")).unwrap_or_default()))
    }

    /// 적어 둔 길로 다시 들어간다. 한 것이 있으면 true.
    fn via(&mut self, s: &Step) -> R<bool> {
        let mut went = false;
        for q in s.via.iter().flatten() {
            let r = halted().and_then(|_| self.guarded(q));
            self.record(q.verbs().first().unwrap_or(&"?"), &r);
            let r = r.map_err(|e| self.no_ask(e))?;
            went |= ![replay::HERE, replay::NONE].contains(&r.as_str());
        }
        Ok(went)
    }

    /// 가리고 있는 창의 단추가 보이면 누른다. 안 보이는 것을 확인하려고 기다리지는 않는다. 늦게 뜬 것은 다음에 볼 때 닫는다.
    fn clear(&mut self, s: &Step, shut: &mut Shut) -> R<bool> {
        for l in s.clear.iter().flat_map(|l| l.all()) {
            if !self.any_now(&Lines::One(l.clone()), &s.r#in)? { continue; }
            let n = shut.entry(l.clone()).or_default();
            *n += 1;
            if *n > SHUTS { return Err(format!("{l} 단추를 {SHUTS}번 눌러도 닫히지 않음")); }
            let r = self.guarded(&Step { click: Some(Target::Ref(l.clone())), r#in: s.r#in.clone(), wait: Some(1500), ..Step::default() });
            self.record("click", &r);
            // 보자마자 스스로 닫힌 것은 괜찮다
            if let Err(e) = r && (self.wanted.is_some() || self.any_there(&Lines::One(l.clone()), &s.r#in)?) { return Err(self.no_ask(e)); }
            return Ok(true);
        }
        Ok(false)
    }

    /// 뜬 창을 닫아 가며 기다린다.
    fn appears(&mut self, s: &Step, until: &Lines, ms: u64) -> R<bool> {
        let (mut t, limit, mut shut) = (Instant::now(), Duration::from_millis(ms.min(60_000)), Shut::new());
        loop {
            halted()?;
            match self.any_there(until, &s.r#in) { Ok(true) => return Ok(true), Err(e) if t.elapsed() >= limit || crate::droid::paused(&e) => return Err(e), _ => {} }
            // 닫고 나면 다음 화면이 뜰 때까지 다시 기다린다
            if self.clear(s, &mut shut)? { t = Instant::now(); } else if t.elapsed() >= limit { return Ok(false); }
            sleep(120);
        }
    }
}

fn tally(done: &[Done], end: &str) -> String {
    let names: Vec<String> = done.iter().map(|d| squeeze(&d.names.join(" "), 40)).collect();
    if names.is_empty() { end.into() } else { format!("{}개 ({}). {end}", names.len(), names.join(" · ")) }
}

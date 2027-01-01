//! 번호 대신 `look`에 보이는 줄로 찾기, 그리고 해낸 단계를 그 모양으로 적어 두기.
use super::*;
use crate::lane::{Place, Recent};
use crate::pick::{Seen, escape};
use crate::proto::Lines;

/// 앱의 요소나 창이 나타나기를 기다리는 시간. 단계에 wait가 있으면 그만큼
const PATIENT: Duration = Duration::from_secs(5);
/// 첫 단계인데 화면이 이만큼 그대로면 줄을 잘못 적은 것이다
pub(super) const HOPELESS: Duration = Duration::from_secs(2);
/// 건너뛴 까닭
pub(super) const HERE: &str = "이미 있어 건너뜀";
pub(super) const LATE: &str = "기다려도 나타나지 않음";
pub(super) const NONE: &str = "없어서 건너뜀";
/// 적어 두는 단계 수
const KEEP: usize = 60;

/// 글이 아니라 요소를 가리키는 줄이면.
pub(super) fn element(s: &str) -> Option<Pick> { Pick::parse(s).filter(Pick::is_element) }

/// 기다릴 것들. 요소를 가리키는 줄이 아니면 그 글이 든 줄을 찾는다.
pub(super) fn wants(l: &Lines) -> Vec<(Option<Pick>, String)> { l.all().iter().map(|q| (element(q), q.to_lowercase())).collect() }

fn seen<'a>(els: &'a [(u32, El)], lines: &'a [String]) -> Vec<Seen<'a>> {
    els.iter().zip(lines).map(|((_, e), l)| Seen { kind: e.kind_name(), name: &e.name, value: e.value.as_deref().unwrap_or(""), line: l }).collect()
}

fn lines(els: &[(u32, El)]) -> Vec<String> { els.iter().map(|(_, e)| e.line()).collect() }

pub(super) fn shown(els: &[(u32, El)], p: &Pick) -> bool {
    let els: Vec<(u32, El)> = els.iter().filter(|(_, e)| e.useful(false)).cloned().collect();
    p.any(&seen(&els, &lines(&els)))
}

fn windows_seen(list: &[Win]) -> Vec<Seen<'_>> {
    list.iter().map(|w| Seen { kind: &w.app, name: &w.title, value: "", line: "" }).collect()
}

pub(super) fn find_window(p: &Pick, spec: &str, before: &HashSet<Hwnd>, limit: Option<Duration>) -> R<Hwnd> {
    let (t, limit) = (Instant::now(), limit.unwrap_or(PATIENT));
    loop {
        halted()?;
        let list = win::list();
        let new: Vec<bool> = list.iter().map(|w| !before.contains(&w.hwnd)).collect();
        match p.one_or_new(&windows_seen(&list), &new) {
            Ok(i) => return Ok(list[i].hwnd),
            Err(e) if t.elapsed() > limit => return Err(format!("{spec} 창 {e}")),
            Err(_) => sleep(100),
        }
    }
}

impl Worker {
    /// 나타나서 자리를 잡을 때까지 기다린다. 하나로 정해지지 않으면 누르지 않는다.
    pub(super) fn find_spot(&mut self, p: &Pick, spec: &str, within: &Option<String>) -> R<Spot> {
        let w = match within { Some(s) => self.window(s)?, None => self.me.cur.ok_or("어느 창인지 in에 적으세요")? };
        win::unfold(w);
        self.me.cur = Some(w);
        let (t, mut was, limit) = (Instant::now(), None, self.patience.unwrap_or(PATIENT));
        let mut shot: Option<droid::Item> = None;
        let (mut last, mut since) = (vec![], Instant::now());
        loop {
            halted()?;
            let v = self.view(w, false)?;
            let els: Vec<(u32, El)> = v.els.iter().filter(|(_, e)| e.useful(false)).cloned().collect();
            match p.one(&seen(&els, &lines(&els))) {
                Ok(i) => {
                    let (n, e) = els[i].clone();
                    if was == Some(e.rect) {
                        self.els.insert(n, e.clone());
                        // 처음 보는 창이면 지금 모습을 기준으로 바뀐 것을 알린다
                        if !self.me.seen.contains_key(&w) { self.remember(w, &v); }
                        return Ok(Spot::El(Box::new(e)));
                    }
                    was = Some(e.rect);
                    sleep(50);
                }
                Err(e) => {
                    was = None;
                    let e = match self.photo_find(p, &v) {
                        Some(Ok((h, now))) => {
                            if shot.as_ref().is_some_and(|o| photo::near(o, &now, 6)) {
                                if !self.me.seen.contains_key(&w) { self.remember(w, &v); }
                                return Ok(Spot::Pic(h, Box::new(now)));
                            }
                            shot = Some(now);
                            if t.elapsed() > limit { return Err(format!("{spec} 자리가 계속 움직임")); }
                            continue;
                        }
                        Some(Err(e)) => e,
                        None => match v.pics { Some(Err(x)) => format!("{e}. {x}"), _ => e },
                    };
                    shot = None;
                    let ids: Vec<u32> = els.iter().map(|(n, _)| *n).collect();
                    if ids != last { (last, since) = (ids, Instant::now()); }
                    if t.elapsed() > limit || self.opening && self.patience.is_none() && since.elapsed() > HOPELESS { return Err(format!("{spec} {e}")); }
                    sleep(100);
                }
            }
        }
    }

    /// 지금 보이는지만 본다. 폰은 화면이 준비된 다음에야 없다고 한다 (ready.rs).
    fn there(&mut self, spec: &str, within: &Option<String>) -> R<bool> {
        let p = Pick::parse(spec).ok_or_else(|| format!("조건에는 look에 보이는 줄을 적으세요: {spec}"))?;
        if self.lane == Lane::Phone || p.is_phone() { return self.droid_there(&p); }
        if p.is_tab() && self.link.up() { return self.web_there(&p, None); }
        if !p.is_element() { return Ok(p.any(&windows_seen(&win::list()))); }
        let tab = match within { Some(s) => self.tab_spec(s)?, None => self.me.web.cur };
        if tab.is_some() { return self.web_there(&p, tab); }
        let w = match within { Some(s) => self.window(s)?, None => self.me.cur.ok_or("어느 창인지 in에 적으세요")? };
        win::unfold(w);
        Ok(self.view(w, false)?.shows(&p))
    }

    /// 이 가운데 하나라도 지금 보이는지.
    pub(super) fn any_there(&mut self, l: &Lines, within: &Option<String>) -> R<bool> {
        if self.lane == Lane::Phone && let Some(all) = l.all().iter().map(|s| element(s)).collect::<Option<Vec<_>>>() { return self.droid_any(&all); }
        for s in l.all() { if self.there(s, within)? { return Ok(true); } }
        Ok(false)
    }

    /// 지금 보이는지만 보고 기다리지 않는다. 되풀이하며 다시 볼 것에 쓴다.
    pub(super) fn any_now(&mut self, l: &Lines, within: &Option<String>) -> R<bool> {
        if self.lane == Lane::Phone && let Some(all) = l.all().iter().map(|s| element(s)).collect::<Option<Vec<_>>>() { return self.droid_glimpse(|els| all.iter().any(|p| droid::any(p, els))); }
        self.any_there(l, within)
    }

    /// `if`와 `unless`를 보고 한다.
    pub(super) fn guarded(&mut self, s: &Step) -> R<String> {
        if let Some(l) = &s.r#if && !self.any_there(l, &s.r#in)? { return Ok(NONE.into()); }
        // 폰에서는 누를 것을 찾는 동안 함께 본다. 화면이 아직 안 떴을 때 정하면 틀린다
        let on = [&s.click, &s.double, &s.right].into_iter().flatten().any(|t| matches!(t, Target::Ref(r) if element(r).is_some()));
        self.skip = s.unless.as_ref().filter(|_| on && self.lane == Lane::Phone).and_then(|l| l.all().iter().map(|s| element(s)).collect::<Option<Vec<_>>>()).unwrap_or_default();
        if let Some(l) = s.unless.as_ref().filter(|_| self.skip.is_empty()) && self.any_there(l, &s.r#in)? { return Ok(HERE.into()); }
        if let Some(t) = &s.stop { return Ok(t.clone()); }
        self.patience = s.wait.filter(|_| s.wait_for.is_none() && s.repeat.is_none()).map(|ms| Duration::from_millis(ms.min(60_000)));
        let r = self.step(s);
        (self.patience, self.skip) = (None, vec![]);
        match r {
            Err(e) if e == HERE => Ok(e),
            Err(e) if e == LATE => Err(s.r#else.clone().unwrap_or(e)),
            r => r,
        }
    }

    pub(super) fn once(&mut self, s: &Step) -> R<String> {
        let (mut kept, at, line) = self.reusable(s);
        self.named = None;
        let r = self.guarded(s)?;
        if [HERE, NONE].contains(&r.as_str()) { return Ok(r); }
        // 이름을 붙였으면 다음에는 좌표가 아니라 그 이름으로 찾는다
        if let Some(line) = self.named.take() {
            for t in [&mut kept.click, &mut kept.double, &mut kept.right, &mut kept.hover].into_iter().flatten() { *t = Target::Ref(line.clone()); }
            kept.r#as = None;
        }
        let end = if s.open.is_some() { self.place() } else { at };
        // 하는 사이 같은 세션이 다른 줄에서 한 것이 끼어들었을 수 있다
        if let Some(p) = at && line.is_some() && self.recent(|r| r.at) != at { kept.r#in = line.flatten().or_else(|| self.place_line(p)); }
        self.recent(|r| {
            r.at = end.or(r.at);
            r.steps.push_back(kept);
            if r.steps.len() > KEEP { r.steps.pop_front(); }
        });
        Ok(r)
    }

    fn recent<T>(&self, f: impl FnOnce(&mut Recent) -> T) -> T { f(self.recents.lock().unwrap_or_else(|e| e.into_inner()).of(&self.who)) }

    fn place(&self) -> Option<Place> { if self.lane == Lane::Phone { return Some(Place::Phone); } self.me.web.cur.map(Place::Tab).or(self.me.cur.map(Place::Win)) }

    fn line_of(&mut self, r: &str) -> Option<(String, Place)> {
        if let Some(n) = r.strip_prefix('p') { return Some((self.droid_line_of(n.parse().ok()?)?, Place::Phone)); }
        let n: u32 = r.strip_prefix('e')?.parse().ok()?;
        if let Some((line, tab)) = self.web_line_of(n) { return Some((line, Place::Tab(tab))); }
        if let Some((line, w)) = self.photo_line_of(n) { return Some((line, Place::Win(w))); }
        let e = self.els.get(&n)?;
        // 메뉴처럼 제목 없는 창은 본 창에서 찾는다
        let w = if win::title(e.hwnd).is_empty() { self.me.cur? } else { e.hwnd };
        let had: Vec<(u32, El)> = self.me.seen.get(&w)?.keys().filter_map(|k| Some((*k, self.els.get(k)?.clone()))).collect();
        let line = Pick::of(&seen(&had, &lines(&had)), had.iter().position(|(k, _)| *k == n)?);
        if !Pick::parse(&line).is_some_and(|p| p.counted()) { return Some((line, Place::Win(w))); }
        // 같은 것이 여럿이면 몇째인지는 다시 읽어야 안다
        let mut els = self.read(w).ok()?;
        els.retain(|(_, e)| e.useful(false));
        let at = els.iter().position(|(k, _)| *k == n)?;
        Some((Pick::of(&seen(&els, &lines(&els)), at), Place::Win(w)))
    }

    fn place_line(&mut self, p: Place) -> Option<String> {
        match p {
            Place::Tab(t) => self.tab_line_of(t),
            Place::Phone => Some("phone".into()),
            Place::Win(w) => Some(format!("{} \"{}\"", exe(w).trim_end_matches(".exe"), escape(&win::title(w)))),
        }
    }

    /// 창이나 탭의 번호면 어디인지.
    fn place_of(&self, spec: &str) -> Option<Place> {
        if is_phone(spec) { return Some(Place::Phone); }
        let n = |c: char| spec.strip_prefix(c).and_then(|n| n.parse::<u32>().ok());
        n('t').map(Place::Tab).or_else(|| self.wins.get(&n('w')?).map(|(w, _)| Place::Win(*w)))
    }

    /// 번호를 줄로 바꾼 단계와, 그 단계를 할 곳. 하고 나면 화면이 바뀌므로 하기 전에 만든다.
    /// 셋째는 어디인지 적지 않은 단계일 때만 있고, 곳이 바뀌었으면 `in`에 적을 말이 들어 있다.
    fn reusable(&mut self, s: &Step) -> (Step, Option<Place>, Option<Option<String>>) {
        let (mut out, mut at) = (s.clone(), None);
        let refs = [&mut out.click, &mut out.double, &mut out.right, &mut out.hover, &mut out.drag, &mut out.scroll, &mut out.to].into_iter().flatten()
            .filter_map(|t| match t { Target::Ref(r) => Some(r), Target::At(_) => None }).chain([&mut out.set, &mut out.into].into_iter().flatten());
        for r in refs { if let Some((line, p)) = self.line_of(r) { *r = line; at = Some(p); } }
        for spec in [&mut out.r#in, &mut out.focus, &mut out.close].into_iter().flatten() {
            if let Some(p) = self.place_of(spec) { at = Some(p); if let Some(l) = self.place_line(p) { *spec = l; } }
        }
        if out.r#in.is_some() || out.focus.is_some() || out.close.is_some() || out.open.is_some() || out.verbs() == ["wait"] { return (out, at, None); }
        let at = at.or(self.place());
        let line = if at != self.recent(|r| r.at) { at.and_then(|p| self.place_line(p)) } else { None };
        (out, at, Some(line))
    }
}

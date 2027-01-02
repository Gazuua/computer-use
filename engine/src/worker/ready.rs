//! 폰 화면이 준비됐는지는 여기서만 정한다. 「있다」는 보이는 대로 믿고, 「없다」는 준비된 화면에서만 믿는다.
//! 앱이 바뀌는 중이거나, 누른 것에 아직 답하지 않았거나, 내용이 오는 중이거나, 움직이는 중이면 준비되지 않은 것이다.
use super::droid::{Els, Item, Screen};
use super::*;
use crate::eye::{Pic, Rest};
use serde_json::{Value, json};

/// 누른 뒤 이만큼 그대로면 눌러도 바뀌지 않는 화면이다
const REACT: Duration = Duration::from_secs(2);
/// 밀거나 글을 넣으면 바로 보인다. 바뀐 것을 알려 주기만 할 때도 이만큼만 기다린다
const GLANCE: Duration = Duration::from_millis(300);
/// 비어 있거나 있던 것만 남은 화면이 채워지기를 기다리는 시간
pub(super) const LOADING: Duration = Duration::from_secs(2);
/// 막 돌아왔으면 제목만 뜨고 목록은 아직일 수 있다. 목록의 끝인 것 같을 때 채워지기를 기다리는 시간
pub(super) const FILLING: Duration = Duration::from_millis(1500);
/// 하고 돌아온 화면에는 「받았어요」 같은 띠가 잠깐 떠서 아래쪽 단추를 가린다. 더 없다고 하기 전에 그것이 걷히기를 기다리는 시간
pub(super) const PASSING: Duration = Duration::from_secs(8);
/// 움직이는 화면이 멎기를 기다리는 시간. 게임처럼 늘 움직이는 앱인 것을 알면 짧게
const MOVING: Duration = Duration::from_secs(4);
const GAME: Duration = Duration::from_millis(900);
/// 앱이 바뀌는 동안 이름이 다시 보이기를 기다리는 시간
const LANDING: Duration = Duration::from_secs(3);

/// 한 번 읽은 화면.
pub(super) struct Look { pub at: Instant, pub who: String, pub pkg: String, pub els: Els, pub pic: Option<(Arc<Pic>, f64)> }

impl Look {
    /// 글과 자리가 그대로인지. 사진에서 읽는 앱은 사진이 그대로이거나, 그림은 움직여도 글이 그대로면 된다.
    fn same(&self, o: &Look) -> bool {
        self.pkg == o.pkg && match (&self.pic, &o.pic) {
            (Some((a, _)), Some((b, _))) => a.still(b) || same_words(&self.els, &o.els),
            (None, None) => self.els.len() == o.els.len() && self.els.iter().zip(&o.els).all(|(a, b)| a.0 == b.0 && a.1.line == b.1.line && a.1.at == b.1.at),
            _ => false,
        }
    }
}

/// 사진에서 읽은 글이 제자리에 그대로인지. 읽을 때마다 한둘은 다르게 읽히고, 잠깐 떴다 지는 글도 있다.
fn same_words(a: &Els, b: &Els) -> bool {
    let words = |v: &Els| v.iter().map(|(_, e)| e).filter(|e| e.kind == "text" && e.name.chars().count() > 1).cloned().collect::<Vec<Item>>();
    let (a, b) = (words(a), words(b));
    let n = a.len().max(b.len());
    let kept = a.iter().filter(|x| b.iter().any(|y| (x.at[0] - y.at[0]).abs() <= 8 && (x.at[1] - y.at[1]).abs() <= 8 && (x.name == y.name || crate::eye::alike(&x.name, &y.name)))).count();
    n >= 4 && kept + 1 + n / 10 >= n
}

/// 마지막으로 한 일과 그 직전의 화면. `slow`면 답이 늦을 수 있는 것(누르기 · 뒤로 · 열기)이다.
struct Did { at: Instant, slow: bool, slid: bool, was: Option<Look> }

#[derive(Default)]
pub(super) struct Ready {
    did: Option<Did>,
    /// 그 뒤로 마지막에 읽은 것
    last: Option<Look>,
    /// 그 앞에 찍은 사진
    before: Option<Arc<Pic>>,
    /// 한 일에 화면이 바뀌었다
    answered: bool,
    still: bool,
    /// 마지막 것은 폰이 스스로 멎기를 기다렸다가 답한 것이다
    quiet: bool,
    /// 움직이기 시작한 때
    since: Option<Instant>,
    rest: Rest,
    /// 기다려도 멎지 않은 앱과 잇달아 그런 횟수
    restless: (String, u32),
}

impl Ready {
    /// 폰에 무엇을 했다. 이제부터 읽는 것은 그 답이다.
    pub fn did(&mut self, op: &str) {
        let was = self.last.take().or_else(|| self.did.take().and_then(|d| d.was));
        self.did = Some(Did { at: Instant::now(), slow: matches!(op, "act" | "touch" | "key" | "open"), slid: op == "scroll", was });
        (self.answered, self.still, self.since, self.rest, self.before) = (false, false, None, Rest::default(), None);
    }

    /// 새로 읽은 것으로 다시 정한다. `quiet`면 폰이 스스로 멎기를 기다렸다가 답한 것이다.
    pub fn see(&mut self, now: Look, quiet: bool) {
        self.quiet = quiet;
        let was = self.did.as_ref().and_then(|d| d.was.as_ref());
        self.answered |= was.or(self.last.as_ref()).is_some_and(|w| !w.same(&now));
        // 있던 것만 남고 반 넘게 사라졌으면 새 내용이 아직 오는 중이다
        let coming = now.pic.is_none() && self.did.as_ref().is_some_and(|d| d.slow && d.at.elapsed() < LOADING)
            && was.is_some_and(|w| now.els.len() * 2 < w.els.len() && now.els.iter().all(|(n, _)| w.els.iter().any(|(m, _)| m == n)));
        let calm = match (&self.last, &now.pic) {
            _ if quiet => true,
            (Some(w), Some((b, _))) if w.pic.is_some() => w.pic.as_ref().is_some_and(|(a, _)| self.rest.see(a, b)) && w.pkg == now.pkg || w.same(&now),
            (Some(w), _) => w.same(&now),
            (None, _) => false,
        };
        // 앱이 바뀌는 중에는 이름이 비어 있다
        self.still = calm && !coming && !now.pkg.is_empty();
        if self.still { (self.since, self.restless) = (None, Default::default()); }
        else {
            let limit = if self.restless.0 == now.pkg && self.restless.1 >= 2 { GAME } else { MOVING };
            let t = *self.since.get_or_insert(now.at);
            // 끝없이 기다리지는 않는다
            if t.elapsed() >= limit {
                self.still = true;
                if self.last.as_ref().is_some_and(|l| l.at.duration_since(t) < limit) { self.restless = (now.pkg.clone(), if self.restless.0 == now.pkg { self.restless.1 + 1 } else { 1 }); }
            }
        }
        self.before = self.last.replace(now).and_then(|l| l.pic).map(|(p, _)| p);
    }

    fn after(&self, react: Duration) -> bool { self.still && (self.answered || self.did.as_ref().is_none_or(|d| d.at.elapsed() >= if d.slow { react } else { GLANCE })) }

    /// 안 보이는 것을 없다고 해도 되는지.
    pub fn sure(&self) -> bool { self.after(REACT) }

    /// 바뀐 것을 알려 줘도 되는지. 답이 늦는 화면이면 보는 쪽이 다시 본다.
    fn shown(&self) -> bool { self.still && self.quiet || self.after(GLANCE) }

    /// 여기까지 보여 주고 답했다. 다음 일을 시킬 때까지 사용자가 화면을 바꿀 수 있다.
    pub fn told(&mut self) { self.before = None; }

    /// 사진에서 읽은 그 자리가 방금 잇달아 찍은 두 장에서 그대로인지. 화면의 다른 곳은 움직여도 된다.
    pub fn steady(&self, e: &Item) -> bool {
        let (Some(a), Some((b, k))) = (&self.before, self.last.as_ref().filter(|l| l.at.elapsed() < Duration::from_millis(100)).and_then(|l| l.pic.as_ref())) else { return false };
        a.calm(b, e.at.map(|v| (v as f64 * k) as i32))
    }

    /// 방금 읽고 아무것도 안 했으면 그것.
    fn fresh(&self, who: &str) -> Option<&Els> { self.last.as_ref().filter(|l| l.at.elapsed() < Duration::from_millis(300) && l.who == who).map(|l| &l.els) }
}

impl Worker {
    /// 방금 읽은 것이 있으면 그것을 쓴다. 누르기 전에는 따로 다시 확인한다.
    pub(super) fn droid_now(&mut self) -> R<Els> {
        match self.mob.ready.fresh(&self.who) { Some(els) => Ok(els.clone()), None => self.droid_read(false) }
    }

    /// 멎은 다음의 화면.
    pub(super) fn droid_ready(&mut self) -> R<Els> {
        // 민 다음에는 폰이 멎었다고 할 때까지 기다리지 않는다. 뒤늦게 뜨는 그림까지 기다리게 된다
        let slid = self.mob.ready.did.as_ref().is_some_and(|d| d.slid);
        loop {
            let els = self.droid_read(!slid && !self.droid_screen().photo)?;
            if self.mob.ready.shown() { return Ok(els); }
            self.droid_rest()?;
        }
    }

    /// 그런 것이 보이는지. 보이면 바로 답하고, 안 보이면 화면이 준비될 때까지 보고 나서 없다고 한다.
    pub(super) fn droid_sees(&mut self, see: impl Fn(&Screen, &Els) -> bool) -> R<bool> {
        let mut els = self.droid_now()?;
        loop {
            if see(self.droid_screen(), &els) { return Ok(true); }
            if self.mob.ready.sure() { return Ok(false); }
            self.droid_rest()?;
            els = self.droid_read(false)?;
        }
    }

    /// 이 가운데 하나라도 지금 보이는지. 안 보여도 기다리지 않는다. 곧 다시 볼 것에만 쓴다.
    pub(super) fn droid_glimpse(&mut self, see: impl Fn(&Els) -> bool) -> R<bool> { Ok(see(&self.droid_now()?)) }

    /// 다시 읽기 전에 잠깐. 안드로이드는 0.3초 안에 또 찍지 못하게 한다.
    fn droid_rest(&mut self) -> R<()> { halted()?; sleep(if self.droid_screen().photo { 200 } else { 80 }); Ok(()) }

    /// 폰의 상태. 앱이 바뀌는 중이면 어느 앱인지 알 때까지 기다린다.
    pub(super) fn droid_landed(&mut self) -> R<Value> {
        let t = Instant::now();
        loop {
            let v = self.droid("state", json!({}))?;
            if v["pkg"].as_str().is_some_and(|p| !p.is_empty()) || v["locked"] == true || v["off"] == true || t.elapsed() > LANDING { return Ok(v); }
            halted()?;
            sleep(120);
        }
    }

    /// 지금 앞에 있는 앱.
    pub(super) fn droid_app(&mut self) -> R<String> { Ok(self.droid_landed()?["pkg"].as_str().unwrap_or("").into()) }

    /// 「뒤로」를 누른 다음 앞에 있는 앱. `was` 그대로면 앱 안에서 한 걸음만 돌아왔거나 듣지 않은 것인데, 화면이 준비된 다음에야 그렇다고 한다.
    pub(super) fn droid_left(&mut self, was: &str) -> R<String> {
        let t = Instant::now();
        loop {
            sleep(100);
            halted()?;
            let pkg = self.droid_front()?;
            if !pkg.is_empty() && pkg != was { return Ok(pkg); }
            // 넘어가는 중에는 읽지 못할 수 있다
            let sure = !pkg.is_empty() && self.droid_read(false).is_ok() && self.mob.ready.sure() && self.droid_screen().pkg == was;
            if sure || t.elapsed() > MOVING { return self.droid_app(); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(pkg: &str, words: &[&str]) -> Look {
        let els = words.iter().map(|w| (w.bytes().map(u32::from).sum(), Item { kind: "text", name: w.to_string(), line: format!("text \"{w}\""), ..Item::default() })).collect();
        Look { at: Instant::now(), who: String::new(), pkg: pkg.into(), els, pic: None }
    }
    /// 그 일을 `ms` 전에 한 것으로.
    fn ago(r: &mut Ready, ms: u64) {
        let by = Duration::from_millis(ms);
        if let Some(d) = &mut r.did { d.at -= by; }
        if let Some(t) = &mut r.since { *t -= by; }
        if let Some(l) = &mut r.last { l.at -= by; }
    }

    #[test]
    fn nothing_is_missing_until_the_screen_answers() {
        let mut r = Ready::default();
        r.see(look("a", &["하나"]), false);
        assert!(!r.sure(), "한 번 봐서는 움직이는지 모른다");
        r.see(look("a", &["하나"]), false);
        assert!(r.sure());
        r.did("act");
        r.see(look("a", &["하나"]), false);
        r.see(look("a", &["하나"]), false);
        assert!(!r.sure() && !r.shown(), "누른 것에 아직 답하지 않았다");
        ago(&mut r, 400);
        assert!(!r.sure() && r.shown());
        r.see(look("", &[]), false);
        r.see(look("", &[]), false);
        assert!(!r.sure(), "앱이 바뀌는 중");
        r.see(look("b", &["둘"]), false);
        assert!(!r.sure());
        r.see(look("b", &["둘"]), false);
        assert!(r.sure(), "바뀌고 멎었다");
        r.did("key");
        r.see(look("b", &["둘"]), false);
        r.see(look("b", &["둘"]), false);
        ago(&mut r, 2000);
        assert!(r.sure(), "눌러도 바뀌지 않는 화면");
        r.did("scroll");
        r.see(look("b", &["둘"]), false);
        r.see(look("b", &["둘"]), false);
        ago(&mut r, 300);
        assert!(r.sure(), "민 것은 바로 보인다");
    }

    #[test]
    fn content_may_still_be_coming() {
        let mut r = Ready::default();
        r.see(look("a", &["머리", "가", "나", "다"]), false);
        r.did("act");
        r.see(look("a", &["머리"]), true);
        assert!(!r.shown(), "있던 것만 남았다");
        r.see(look("a", &["머리", "라", "마"]), true);
        assert!(r.sure());
        r.did("act");
        r.see(look("a", &["머리"]), true);
        ago(&mut r, 2000);
        r.see(look("a", &["머리"]), true);
        assert!(r.sure(), "기다려도 오지 않으면 그것이 다다");
    }

    #[test]
    fn pictures_may_move_while_the_words_stay() {
        let at = |v: &[(&str, i32)]| v.iter().map(|(n, y)| (0, Item { kind: "text", name: n.to_string(), at: [0, *y, 100, y + 40], ..Item::default() })).collect::<Els>();
        let page = [("할 일 보기", 100), ("여섯째 상자", 900), ("열쇠 쓰기", 1200), ("문 두드리기", 1200), ("0개 남음", 1300)];
        assert!(same_words(&at(&page), &at(&page)));
        // 잠깐 뜬 글 하나는 괜찮다
        assert!(same_words(&at(&page), &at(&[&page[..], &[("받았어요", 1700)]].concat())));
        // 밀리는 중이거나 다른 화면
        assert!(!same_words(&at(&page), &at(&page.map(|(n, y)| (n, y - 60)))));
        assert!(!same_words(&at(&page), &at(&[("할 일 보기", 100), ("하고 받기", 700), ("열쇠 1개", 900), ("열쇠 1개", 1000)])));
        // 글이 몇 없으면 모른다
        assert!(!same_words(&at(&page[..2]), &at(&page[..2])));
    }

    #[test]
    fn restless_screens_are_not_waited_for_long() {
        let mut r = Ready::default();
        for (round, ms) in [(0, 4000), (1, 4000), (2, 900), (3, 900)] {
            r.did("act");
            r.see(look("game", &["1"]), false);
            r.see(look("game", &["2"]), false);
            assert!(!r.sure(), "{round}");
            ago(&mut r, ms - 100);
            r.see(look("game", &["3"]), false);
            assert!(!r.sure(), "{round}");
            ago(&mut r, 100);
            r.see(look("game", &["4"]), false);
            assert!(r.sure(), "{round}");
            r.see(look("game", &["5"]), false);
            assert_eq!(r.restless.1, round + 1);
        }
        r.see(look("game", &["5"]), false);
        assert_eq!(r.restless.1, 0, "멎는 것을 보면 다시 처음부터");
    }
}

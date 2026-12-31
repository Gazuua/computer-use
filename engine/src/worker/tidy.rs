//! 폰의 앱 닫기. 최근 앱 화면에서 카드를 위로 밀어 닫는다. 시키면 이번에 새로 뜬 것만 골라 닫고, 그 전부터 있던 것은 그대로 둔다.
use super::droid::Item;
use super::*;

/// 최근 앱 화면을 넘겨 보는 수
const TURNS: u32 = 24;
/// 떠 있던 앱이 처음 차례 그대로 이만큼 이어지면, 그보다 오래된 것은 그동안 쓰지 않은 것이다. 새로 뜬 것도 거기에는 없다
const UNTOUCHED: usize = 3;
/// 우리 앱. 열지도 누르지도 닫지도 않는다
const OURS: [&str; 4] = ["PC 승인", "폰 조작", "io.github.gazuua.pcapprove", "io.github.gazuua.pcphone"];

pub(super) fn ours(name: &str) -> bool { OURS.iter().any(|o| same(o, name)) }

/// 넘긴 뒤에도 그대로인지. 멎은 자리는 한두 점씩 다르다.
fn still(a: &[Item], b: &[Item]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.name == b.name && a.at.iter().zip(&b.at).all(|(x, y)| (x - y).abs() <= 12)) }

/// 카드의 이름. 새것부터. 오른쪽이 새것이다.
fn newest(v: &[Item]) -> Vec<&str> {
    let mut v: Vec<&Item> = v.iter().collect();
    v.sort_by_key(|c| -c.at[0]);
    v.into_iter().map(|c| c.name.as_str()).collect()
}

/// 여기부터는 `old`를 읽은 뒤로 쓰지 않은 앱들인지.
fn untouched(now: &[Item], old: &[String]) -> bool { newest(now).windows(UNTOUCHED).any(|w| old.windows(UNTOUCHED).any(|o| w.iter().zip(o).all(|(a, b)| same(a, b)))) }

/// 시작할 때 떠 있던 앱들. 새것부터. `held`면 여러 `do`에 걸쳐 쓴다.
pub(super) struct Before { names: Vec<String>, held: bool }

fn same(a: &str, b: &str) -> bool {
    let t = |s: &str| s.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect::<String>();
    t(a) == t(b)
}

impl Worker {
    /// 화면에 보이는 앱 카드. 이름이 안 읽히는 먼 것은 넘기면 읽힌다.
    fn cards(&mut self) -> R<Vec<Item>> {
        self.droid_ready()?;
        Ok(self.named_cards())
    }

    fn named_cards(&mut self) -> Vec<Item> { self.all_cards().filter(|e| !e.name.is_empty()).cloned().collect() }

    fn all_cards(&mut self) -> impl Iterator<Item = &Item> {
        let (_, tall) = self.droid_size();
        self.droid_items().iter().filter(move |e| e.kind == "item" && !e.photo && e.at[3] - e.at[1] > tall / 4)
    }

    /// 가운데 카드보다 오래된 것이 더 없는지. 멎은 화면에서만 안다.
    fn at_oldest(&mut self) -> bool {
        let (wide, _) = self.droid_size();
        !self.all_cards().any(|e| e.center().0 < wide * 2 / 5)
    }

    /// 최근 앱을 연다. 카드가 나타날 때까지 잠깐 기다린다. 끝까지 없으면 빈 목록.
    fn recents(&mut self) -> R<Vec<Item>> {
        // 이미 떠 있는데 또 누르면 앞에 쓰던 앱으로 넘어간다. 홈으로 나갔다가 연다
        if self.droid_front()?.contains("launcher") && self.cards().is_ok_and(|v| !v.is_empty()) { self.droid_key("home")?; self.droid_ready()?; }
        self.droid_key("recents")?;
        let t = Instant::now();
        loop {
            halted()?;
            match self.cards() { Ok(v) if !v.is_empty() || t.elapsed() > Duration::from_secs(2) => return Ok(v), Err(e) if t.elapsed() > Duration::from_secs(2) => return Err(e), _ => sleep(150) }
        }
    }

    /// 카드들을 옆으로 `dx`만큼 `ms` 동안 민다. 오른쪽으로 밀면 더 오래된 것이 나온다. 빨리 밀면 미끄러져 더 간다.
    fn slide(&mut self, dx: i32, ms: u64) -> R<()> {
        let (wide, tall) = self.droid_size();
        let (x, y) = (wide / 2 - dx / 2, tall / 2);
        self.touch(&[(x, y), (x + dx, y)], ms, 1, 0)
    }

    /// 떠 있는 앱의 이름을 모두 읽고 하던 화면으로 돌아온다.
    fn running(&mut self) -> R<Vec<String>> {
        let home = self.droid_front()?.contains("launcher");
        let (mut names, mut now): (Vec<String>, _) = (vec![], self.recents()?);
        let (wide, _) = self.droid_size();
        // 이름만 읽으면 되니 미끄러지는 것이 멎기를 기다리지 않는다. 앞에서 본 카드가 하나도 안 남았으면 건너뛴 것이 있을 수 있어, 되돌아가 한 장씩 본다
        let (mut quick, mut rest) = (true, now.clone());
        for _ in 0..TURNS * 2 {
            for n in newest(&now) { if !names.iter().any(|x| x == n) { names.push(n.into()); } }
            if now.is_empty() { break; }
            self.slide(wide / 2, 350)?;
            if quick {
                self.droid_now()?;
                let next = self.named_cards();
                if next.iter().any(|c| !names.contains(&c.name)) {
                    if next.iter().any(|c| names.contains(&c.name)) { now = next; continue; }
                    quick = false;
                    self.slide(-wide / 2, 350)?;
                }
            }
            let next = self.cards()?;
            let end = still(&next, &rest) || self.at_oldest();
            (rest, now) = (next.clone(), next);
            if end { for n in newest(&now) { if !names.iter().any(|x| x == n) { names.push(n.into()); } } break; }
        }
        self.leave(home)?;
        Ok(names)
    }

    /// 최근 앱에서 하던 화면으로 돌아온다. 카드를 넘긴 뒤의 첫 「뒤로」는 듣지 않을 때가 있어, 쓰던 앱이 있었으면 나갔는지 보고 다시 누른다.
    fn leave(&mut self, home: bool) -> R<()> {
        for _ in 0..3 {
            self.droid_key("back")?;
            if home { return Ok(()); }
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(800) {
                halted()?;
                if !self.droid_front()?.contains("launcher") { return Ok(()); }
                sleep(100);
            }
            // 늦게 넘어가는 중에 또 누르면 앱 안에서 뒤로 간다. 카드가 아직 보일 때만 다시 누른다
            if self.cards()?.is_empty() || !self.droid_front()?.contains("launcher") { return Ok(()); }
        }
        Err("최근 앱 화면에서 나오지 못함".into())
    }

    /// `which`에 맞는 앱을 닫는다. `one`이면 하나 닫고 끝낸다. `old`가 처음 차례 그대로 나오면 그 뒤는 보지 않는다. 닫은 것과 못 닫은 것.
    fn shut(&mut self, which: &dyn Fn(&str) -> bool, one: bool, old: &[String]) -> R<(Vec<String>, Vec<String>)> {
        let (mut done, mut stuck): (Vec<String>, Vec<String>) = (vec![], vec![]);
        let mut now = self.recents()?;
        let (wide, tall) = self.droid_size();
        // 한 장 넘기는 거리는 최근 앱의 모양마다 다르다. 넘어간 것을 보고 맞춘다
        let (mut pace, mut tune, mut last) = (wide * 37 / 100, wide / 12, 0);
        for _ in 0..TURNS {
            halted()?;
            let hit = now.iter().find(|c| which(&c.name) && !ours(&c.name) && !stuck.contains(&c.name)).cloned();
            let count = |v: &[Item], n: &str| v.iter().filter(|c| c.name == n).count();
            let next = match &hit {
                Some(c) => {
                    let (x, y) = c.center();
                    let off = wide / 2 - x;
                    // 옆의 카드는 가운데 것에 가려 있다. 한 장씩 가운데로 가져온 다음 민다
                    if off.abs() > wide / 10 {
                        self.slide(off.signum() * pace, 600)?;
                        let next = self.cards()?;
                        let by = if still(&next, &now) { 1 } else if next.iter().any(|n| n.name == c.name && (wide / 2 - n.center().0) * off.signum() < -wide / 10) { -1 } else { 0 };
                        if by == 1 && pace > wide * 6 / 10 { stuck.push(c.name.clone()); }
                        if by * last < 0 { tune = (tune / 2).max(8); }
                        if by != 0 { last = by; pace += by * tune; }
                        next
                    } else {
                        self.touch(&[(x, y), (x, y - tall * 2 / 5)], 180, 1, 0)?;
                        let next = self.cards()?;
                        if count(&next, &c.name) < count(&now, &c.name) { done.push(c.name.clone()); } else { stuck.push(c.name.clone()); }
                        next
                    }
                }
                None if now.is_empty() || untouched(&now, old) => break,
                None => {
                    self.slide(wide / 2, 350)?;
                    let next = self.cards()?;
                    if still(&next, &now) { break; }
                    next
                }
            };
            now = next;
            if one && !done.is_empty() { break; }
        }
        self.droid_key("home")?;
        Ok((done, stuck))
    }

    /// 이름으로 닫기.
    pub(super) fn shut_app(&mut self, name: &str) -> R<String> {
        let (done, stuck) = self.shut(&|n| same(n, name), true, &[])?;
        match (done.is_empty(), stuck.is_empty()) { (false, _) => Ok(format!("{} 닫음", done[0])), (_, false) => Err(format!("{name}이(가) 닫히지 않음")), _ => Err(format!("최근 앱에 {name}이(가) 없음")) }
    }

    /// 지금 떠 있는 앱을 기억한다. 못 읽으면 기억하지 않고, 그러면 나중에 아무것도 닫지 않는다.
    pub(super) fn tidy_start(&mut self, held: bool) {
        // 최근 앱을 읽은 것은 보여 준 화면이 아니다. 되돌려 놓지 않으면 하던 앱을 사용자가 바꾼 것으로 본다
        let shown = std::mem::take(self.droid_shown());
        let v = self.running();
        *self.droid_shown() = shown;
        self.record("recents", &v.as_ref().map(|v| format!("떠 있는 앱 {}개", v.len())).map_err(Clone::clone));
        *self.droid_before() = v.ok().map(|names| Before { names, held });
    }

    /// 단계에 새로 뜬 앱을 닫는 것이 있으면 시작하기 전에 지금 것을 기억한다. 승인을 받고 이어서 할 때는 앞에서 기억한 것을 쓴다.
    pub(super) fn tidy_ready(&mut self, steps: &[Step]) {
        if self.lane != Lane::Phone || self.granted.is_some() || !steps.iter().any(|s| s.new && s.close.is_some()) { return; }
        if !self.droid_before().as_ref().is_some_and(|b| b.held) { self.tidy_start(false); }
    }

    /// 기억한 뒤에 새로 뜬 앱을 모두 닫는다.
    pub(super) fn tidy_end(&mut self, last: bool) -> R<String> {
        let Some(b) = self.droid_before().take() else { return Ok("떠 있던 앱을 몰라 닫지 않음".into()) };
        let r = self.shut(&|n| !b.names.iter().any(|x| same(x, n)), false, &b.names);
        if b.held && !last { *self.droid_before() = Some(b); }
        let (done, stuck) = r?;
        let mut t = if done.is_empty() { "새로 뜬 앱 없음".into() } else { format!("{} 닫음", done.join(" · ")) };
        if !stuck.is_empty() { t += &format!(", 못 닫음: {}", stuck.join(" · ")); }
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_at_apps_not_used_since() {
        let old: Vec<String> = ["지도", "메모", "메시지", "사진", "시계"].map(String::from).to_vec();
        // 화면에는 왼쪽이 오래된 것
        let page = |v: &[&str]| v.iter().enumerate().map(|(i, n)| Item { name: n.to_string(), at: [i as i32 * 300, 0, i as i32 * 300 + 280, 900], ..Item::default() }).collect::<Vec<_>>();
        assert_eq!(newest(&page(&["메시지", "메모", "지도"])), ["지도", "메모", "메시지"]);
        assert!(untouched(&page(&["메시지", "메모", "지도"]), &old) && untouched(&page(&["시계", "사진", "메시지", "가게"]), &old));
        // 그사이 쓴 앱은 차례가 바뀌어 있다. 그 뒤에 새것이 있을 수 있다
        assert!(!untouched(&page(&["가게", "메모", "지도"]), &old) && !untouched(&page(&["지도", "메모", "메시지"]), &old));
        assert!(!untouched(&page(&["메모", "지도"]), &old) && !untouched(&page(&["메시지", "메모", "지도"]), &old[..2]) && !untouched(&[], &old));
    }
}

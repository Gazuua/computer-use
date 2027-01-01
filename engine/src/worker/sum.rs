//! 화면의 금액을 더해 기억했다가 화면의 숫자판으로 누르기. 그날그날 다른 금액을 저장한 명령에서 다룬다.
//! 하나라도 확실하지 않으면 누르지 않는다. 덜 읽은 금액도 그럴듯해 보인다.
use super::droid::{Item, any, is_pin_pad};
use super::photo::pad;
use super::*;
use crate::proto::Lines;

/// 숫자 하나를 누르고 다음 것을 누르기까지(ms). 더 빠르면 빠뜨리는 앱이 있다
const GAP: u64 = 180;
/// 다 누른 뒤 금액이 화면에 나오기를 기다리는 시간
const SHOWN: Duration = Duration::from_secs(5);

/// 「+ 1 ,099원」 -> 1099. 쉼표 자리가 맞지 않으면 숫자를 빠뜨리고 읽은 것이다.
fn won(s: &str) -> Option<u64> {
    let t = s.trim().strip_suffix('원')?.trim_start_matches(['+', '-', '−', ' ']);
    let parts: Vec<&str> = t.split([' ', ',', '.']).filter(|p| !p.is_empty()).collect();
    let (first, rest) = parts.split_first()?;
    if !parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit())) { return None; }
    (rest.is_empty() || first.len() <= 3 && rest.iter().all(|p| p.len() == 3)).then(|| parts.concat().parse().ok())?
}

/// 금액. 읽은 것들이 서로 다르면 모르는 것으로 친다.
fn amount(e: &Item) -> Option<u64> {
    let mut v: Vec<u64> = std::iter::once(&e.name).chain(&e.names).filter_map(|n| won(n)).collect();
    v.dedup();
    match v[..] { [n] => Some(n), _ => None }
}

fn comma(n: u64) -> String {
    let s = n.to_string();
    s.char_indices().flat_map(|(i, c)| (i > 0 && (s.len() - i).is_multiple_of(3)).then_some(',').into_iter().chain([c])).collect()
}

/// `until`보다 위에서, 옆에 `only`가 있는 `want`를 모두 더한다. 줄의 수와 읽은 금액의 수가 다르면 덜 읽은 것이다.
fn add_up(els: &[(u32, Item)], want: &Pick, only: &[Pick], until: &[Pick]) -> R<u64> {
    let is = |l: &[Pick], i: usize| l.iter().any(|p| any(p, &els[i..i + 1]));
    let y = |i: usize| els[i].1.center().1;
    let end = (0..els.len()).filter(|i| is(until, *i)).map(y).min();
    let above: Vec<usize> = (0..els.len()).filter(|i| end.is_none_or(|end| y(*i) < end)).collect();
    let tags: Vec<usize> = above.iter().copied().filter(|i| is(only, *i)).collect();
    if tags.is_empty() { return if end.is_some() { Ok(0) } else { Err("더할 줄이 보이지 않음".into()) }; }
    let near = |i: usize| { let e = &els[i].1; tags.iter().any(|t| (y(*t) - y(i)).abs() <= (e.at[3] - e.at[1]) * 3 / 2) };
    let hits: Vec<usize> = above.iter().copied().filter(|i| is(std::slice::from_ref(want), *i) && near(*i)).collect();
    if hits.len() != tags.len() { return Err(format!("줄은 {}개인데 금액은 {}개만 읽힘", tags.len(), hits.len())); }
    hits.iter().map(|i| amount(&els[*i].1).ok_or_else(|| format!("금액을 확실히 읽지 못함: {}", els[*i].1.name))).sum()
}

/// 1부터 9까지 세 줄, 그 아래 가운데에 0이 있는 숫자판에서 0~9의 자리. 차례를 섞은 판이면 None.
fn keys(items: &[Item]) -> Option<[(i32, i32); 10]> {
    let spots: Vec<(i32, (i32, i32))> = items.iter().filter(|e| e.name.len() == 1).filter_map(|e| Some((e.name.parse().ok()?, e.center()))).collect();
    let cell = |d: i32| if d == 0 { (1, 3) } else { ((d - 1) % 3, (d - 1) / 3) };
    for (a, p) in &spots {
        for (b, q) in &spots {
            let ((c, r), (c2, r2)) = (cell(*a), cell(*b));
            if c2 <= c || r2 <= r || q.0 <= p.0 || q.1 <= p.1 { continue; }
            let (dx, dy) = ((q.0 - p.0) / (c2 - c), (q.1 - p.1) / (r2 - r));
            let at = |d: i32| { let (x, y) = cell(d); (p.0 + (x - c) * dx, p.1 + (y - r) * dy) };
            let on = |d: i32| spots.iter().any(|(n, s)| *n == d && (s.0 - at(d).0).abs() * 5 <= dx && (s.1 - at(d).1).abs() * 5 <= dy);
            if on(0) && (1..=9).filter(|d| on(*d)).count() >= 7 { return Some(std::array::from_fn(|d| at(d as i32))); }
        }
    }
    None
}

/// 숫자판 위의 맨 위 금액. 지금 넣은 것이 거기 나온다.
fn entered(items: &[Item], top: i32) -> Option<u64> {
    items.iter().filter(|e| e.center().1 < top).filter_map(|e| Some((e.at[1], amount(e)?))).min().map(|(_, n)| n)
}

impl Worker {
    /// 폰을 다시 읽어 가며 `f`가 될 때까지. 끝내 안 되면 마지막 까닭.
    fn droid_until<T>(&mut self, limit: Duration, mut f: impl FnMut(&[(u32, Item)]) -> R<Option<T>>) -> R<T> {
        let t = Instant::now();
        loop {
            halted()?;
            let why = match self.droid_read(false) {
                Err(e) if crate::droid::paused(&e) => return Err(e),
                Err(e) => e,
                Ok(els) => match f(&els) { Ok(Some(v)) => return Ok(v), Ok(None) => "화면이 계속 바뀜".into(), Err(e) => e },
            };
            if t.elapsed() > limit { return Err(why); }
            sleep(200);
        }
    }

    /// `sum`: 두 번 읽어 같을 때만 기억한다. 0이면 기억하지 않고, 부른 쪽이 거기서 끝낸다.
    pub(super) fn droid_add(&mut self, s: &Step) -> R<String> {
        let pick = |l: &str| replay::element(l).ok_or_else(|| format!("look에 보이는 줄을 적으세요: {l}"));
        let picks = |l: &Option<Lines>| l.iter().flat_map(|l| l.all()).map(|l| pick(l)).collect::<R<Vec<Pick>>>();
        let (want, only, until) = (pick(s.sum.as_deref().unwrap_or_default())?, picks(&s.beside)?, picks(&s.until)?);
        let mut was = None;
        let n = self.droid_until(self.patience.unwrap_or(Duration::from_secs(8)), |els| {
            let n = add_up(els, &want, &only, &until).inspect_err(|_| was = None)?;
            Ok((was.replace(n) == Some(n)).then_some(n))
        })?;
        let max = s.max.unwrap_or(0) as u64;
        if n > max { return Err(format!("{}원은 정해 둔 {}원보다 많아 멈춤", comma(n), comma(max))); }
        if n == 0 { return Ok(s.r#else.clone().unwrap_or_else(|| "더할 금액이 없음".into())); }
        *self.droid_sum() = Some(n);
        Ok(format!("{}원", comma(n)))
    }

    /// `dial`: 기억한 금액을 누르고, 화면에 그 금액이 나왔는지 본다. 한 번 쓰면 잊는다.
    pub(super) fn droid_dial(&mut self) -> R<String> {
        let n = self.droid_sum().take().ok_or("앞에 sum이 없음")?;
        let pad = self.droid_until(self.patience.unwrap_or(Duration::from_secs(8)), |els| {
            let items: Vec<Item> = els.iter().map(|(_, e)| e.clone()).collect();
            if is_pin_pad(els) || pad(&items).is_some() { return Ok(Some(None)); }
            keys(&items).map(|k| Some(Some(k))).ok_or_else(|| "숫자판이 보이지 않음".to_string())
        })?.ok_or("비밀번호 숫자판은 사용자가 직접 눌러야 함")?;
        let app = self.droid_screen().pkg.clone();
        for d in n.to_string().bytes() {
            halted()?;
            if self.droid_front()? != app { return Err("누르는 사이 폰이 다른 앱으로 바뀌어 멈춤".into()); }
            self.touch(&[pad[(d - b'0') as usize]], 60, 1, 0)?;
            sleep(GAP);
        }
        let top = pad[1].1;
        self.droid_until(SHOWN, |els| {
            let items: Vec<Item> = els.iter().map(|(_, e)| e.clone()).collect();
            match entered(&items, top) { Some(m) if m == n => Ok(Some(())), m => Err(format!("{}원을 눌렀는데 화면에는 {}", comma(n), m.map_or("금액이 안 보임".into(), |m| format!("{}원", comma(m))))) }
        })?;
        Ok(format!("{}원 누름", comma(n)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, x: i32, y: i32) -> (u32, Item) { (0, Item { photo: true, kind: "text", name: name.into(), names: vec![name.into()], at: [x, y, x + 100, y + 40], ..Item::default() }) }
    fn p(s: &str) -> Pick { Pick::parse(s).unwrap() }

    #[test]
    fn amounts_with_a_lost_digit_are_refused() {
        for (s, n) in [("+ 1 ,099원", 1099), ("1,099원", 1099), ("26 001 099원", 26_001_099), ("-500원", 500), ("1099원", 1099), ("0원", 0)] { assert_eq!(won(s), Some(n), "{s}"); }
        for s in ["1,09원", "1 1,099원", "1,O99원", "1,099", "원", "1,099원 | 뺄 수 있는 금액 26,001,099원", "+1만"] { assert_eq!(won(s), None, "{s}"); }
        let two = |a: &str, b: &str| Item { name: a.into(), names: vec![a.into(), b.into()], ..Item::default() };
        assert_eq!((amount(&two("1,099원", "1 099원")), amount(&two("1,099원", "1,089원"))), (Some(1099), None));
        assert_eq!((comma(7), comma(1099), comma(26_001_099)), ("7".into(), "1,099".into(), "26,001,099".into()));
    }

    #[test]
    fn adds_only_what_came_after_the_last_one() {
        let sum = |v: &[(u32, Item)]| add_up(v, &p("text \"+*원\""), &[p("text \"용돈\"")], &[p("text \"저금통으로\"")]);
        let row = |name: &str, won: &str, y: i32| vec![e(name, 0, y), e(won, 600, y), e("잔액 9,000원", 600, y + 60)];
        let all = |v: &[Vec<(u32, Item)>]| v.concat();
        assert_eq!(sum(&all(&[row("용돈", "+ 1 ,099원", 100), row("저금통으로", "-500원", 300), row("용돈", "+500원", 500)])), Ok(1099));
        // 그사이 넣은 다른 돈은 빼고 더한다
        assert_eq!(sum(&all(&[row("용돈", "+300원", 100), row("세뱃돈", "+50,000원", 300), row("용돈", "+200원", 500), row("저금통으로", "-1원", 700)])), Ok(500));
        assert_eq!(sum(&all(&[row("저금통으로", "-500원", 100), row("용돈", "+500원", 300)])), Ok(0));
        assert!(sum(&row("세뱃돈", "+500원", 100)).unwrap_err().contains("보이지 않음"));
        assert!(sum(&all(&[row("용돈", "1,099원", 100), row("저금통으로", "-1원", 300)])).unwrap_err().contains("금액은 0개"));
        assert!(sum(&all(&[row("용돈", "+1,09원", 100), row("저금통으로", "-1원", 300)])).unwrap_err().contains("확실히"));
    }

    #[test]
    fn finds_the_keys() {
        let key = |d: i32| { let (c, r) = if d == 0 { (1, 3) } else { ((d - 1) % 3, (d - 1) / 3) }; e(&d.to_string(), 100 + c * 360, 1300 + r * 170).1 };
        let mut v: Vec<Item> = (0..10).map(key).collect();
        // 화면 맨 아래의 홈 단추가 0으로 읽힌다
        v.push(e("0", 460, 2200).1);
        let k = keys(&v).unwrap();
        for d in 0..10 { assert_eq!(k[d as usize], key(d).center(), "{d}"); }
        // 두 개까지는 못 읽어도 자리를 안다. 0은 읽어야 한다
        let without = |no: &[&str]| v.iter().filter(|e| !no.contains(&e.name.as_str())).cloned().collect::<Vec<_>>();
        assert_eq!(keys(&without(&["5", "9"])).unwrap()[9], key(9).center());
        assert!(keys(&without(&["0"])).is_none() && keys(&without(&["1", "5", "9"])).is_none());
        // 차례를 섞은 판
        let mixed: Vec<Item> = (0..10).map(|d| Item { name: ((d * 7 + 3) % 10).to_string(), ..key(d) }).collect();
        assert!(keys(&mixed).is_none());
    }

    #[test]
    fn the_first_amount_is_the_entered_one() {
        let v: Vec<Item> = [e("1,099원", 40, 600), e("9,000원", 400, 700), e("3,000원", 40, 1500)].into_iter().map(|(_, e)| e).collect();
        assert_eq!((entered(&v, 1300), entered(&v, 100)), (Some(1099), None));
    }
}

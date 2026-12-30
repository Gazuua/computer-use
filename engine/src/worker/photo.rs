//! 요소를 알려 주지 않는 창과 폰 화면을 사진에서 읽어 조작하기. 폰과 PC가 함께 쓰는 것이 앞에, PC의 창이 뒤에 있다.
use super::droid::{Item, any, one, says, seen};
use super::*;
use crate::eye::{self, Names, Pic};

const LOST: &str = "화면이 바뀌어 그 요소가 없음. look을 다시 하세요";
/// 창틀에 늘 있는 것. 이것만 있으면 속은 알려 주지 않는 창이다
const FRAME: [&str; 12] = ["최소화", "최대화", "이전 크기로 복원", "복원", "닫기", "시스템", "minimize", "maximize", "restore", "restore down", "close", "system"];

/// 승인 창에 적을 글. 흔한 이름표는 바로잡고, 금액이 읽을 때마다 다르면 그대로 알린다.
pub(super) fn mended(e: &Item) -> String {
    const LABELS: [&str; 14] = ["받는 분", "받는 사람", "보내는 분", "이체금액", "이체 금액", "보내는 금액", "입금계좌", "출금계좌", "예금주", "수수료", "결제금액", "총 결제금액", "주문금액", "배송비"];
    if let Some(l) = LABELS.iter().find(|l| e.names.iter().any(|t| eye::alike(t, l))) { return l.to_string(); }
    let digits = |t: &str| t.chars().filter(char::is_ascii_digit).collect::<String>();
    let other: Vec<&str> = e.names.iter().skip(1).filter(|t| is_money(t) && digits(t) != digits(&e.name)).map(String::as_str).collect();
    if is_money(&e.name) && !other.is_empty() { format!("{} (다르게도 읽힘: {})", e.name, other.join(", ")) } else { e.name.clone() }
}

/// 두 자리가 거의 같은지. 사진에서 찾은 자리는 조금씩 흔들린다.
pub(super) fn near(a: &Item, b: &Item, by: i32) -> bool { let (a, b) = (a.center(), b.center()); (a.0 - b.0).abs().max((a.1 - b.1).abs()) <= by }

/// 사진에서 찾은 것들을 요소로. `k`는 사진이 폰 화면의 몇 배인지.
pub(super) fn pictured(p: &Pic, k: f64, names: &Names) -> R<Vec<Item>> {
    let mut out: Vec<Item> = p.scan()?.into_iter().map(|t| {
        let given = p.stamp(t.at).and_then(|s| names.find(&s).map(str::to_string));
        let kind = if t.text.is_empty() { "image" } else { "text" };
        let mut all: Vec<String> = given.into_iter().chain([t.text]).chain(t.also).filter(|t| !t.is_empty()).collect();
        all.dedup();
        let at = t.at.map(|v| (v as f64 / k) as i32);
        let pct = |v: i32, of: usize| (v as f64 * k / of as f64 * 20.0).round() as i32 * 5;
        let name = squeeze(all.first().map_or("", |t| t.as_str()), 200);
        let line = if name.is_empty() { format!("{kind} [이름 없음: 가로 {}% 세로 {}%]", pct((at[0] + at[2]) / 2, p.w), pct((at[1] + at[3]) / 2, p.h)) } else { format!("{kind} \"{name}\"") };
        Item { kind, name, names: all, line, at, photo: true, ..Item::default() }
    }).collect();
    let mut count: HashMap<String, u64> = HashMap::new();
    for e in &mut out {
        let n = count.entry(e.line.clone()).or_default();
        *n += 1;
        let mut h = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&(&e.line, *n), &mut h);
        // 폰이 매기는 번호와 섞이지 않게
        e.node = std::hash::Hasher::finish(&h) | 1 << 63;
    }
    for e in &mut out { e.twin = count[&e.line] > 1; }
    Ok(out)
}

/// 비밀번호를 누르는 판이 떠 있으면 그 테두리. 안의 것은 사용자가 직접 누른다.
pub(super) fn pad(items: &[Item]) -> Option<[i32; 4]> {
    let asks = |t: &str| is_secret(t) || t.split_whitespace().any(|w| ["비밀번호", "인증번호", "보안카드"].iter().any(|s| eye::alike(&w.chars().take(4).collect::<String>(), s)));
    if !items.iter().any(|e| e.names.iter().any(|t| asks(t))) { return None; }
    let keys: Vec<&Item> = items.iter().filter(|e| e.name.chars().count() == 1).collect();
    if keys.len() < 6 { return None; }
    let (w, h) = (keys.iter().map(|e| e.at[2] - e.at[0]).max()?, keys.iter().map(|e| e.at[3] - e.at[1]).max()?);
    let b = keys.iter().fold([i32::MAX, i32::MAX, 0, 0], |b, e| [b[0].min(e.at[0]), b[1].min(e.at[1]), b[2].max(e.at[2]), b[3].max(e.at[3])]);
    Some([b[0] - w * 2, b[1] - h, b[2] + w * 2, b[3] + h])
}

/// 그 자리를 누르면 무엇이 눌리는지. `edge`는 그 자리를 품은 단추의 테두리로, 빈 곳을 눌러도 안의 글이 이름이 된다.
pub(super) fn under(items: &[Item], edge: Option<[i32; 4]>, el: Option<Item>, (x, y): (i32, i32)) -> R<Item> {
    let within = |b: &[i32; 4], x: i32, y: i32| x >= b[0] && x < b[2] && y >= b[1] && y < b[3];
    if pad(items).is_some_and(|b| within(&b, x, y)) { return Err("비밀번호 자판은 사용자가 직접 눌러야 함".into()); }
    let mut inside: Vec<&Item> = edge.map(|b| items.iter().filter(|e| !e.name.is_empty() && { let c = e.center(); within(&b, c.0, c.1) }).collect()).unwrap_or_default();
    // 글이 여럿 든 것은 단추가 아니라 카드다. 가까운 것만 본다
    if inside.len() > 4 { inside.clear(); }
    let whole = inside.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(" ");
    let close = items.iter().filter(|e| !e.name.is_empty() && { let m = (e.at[3] - e.at[1]) * 4 / 5; within(&[e.at[0] - m, e.at[1] - m, e.at[2] + m, e.at[3] + m], x, y) });
    let mut names: Vec<String> = el.iter().flat_map(|e| e.names.clone()).collect();
    for t in close.chain(inside).flat_map(|e| e.names.iter().cloned()).chain([whole]) { if !t.is_empty() && !names.contains(&t) { names.push(t); } }
    Ok(Item { name: names.first().cloned().unwrap_or_default(), names, ..el.unwrap_or(Item { photo: true, at: [x, y, x, y], ..Item::default() }) })
}

/// 새로 읽은 것에서 아까 그것. 똑같은 이름이 여럿이면 그 자리에 그대로 있을 때만. 똑같은 것이 없으면 그 자리에서 조금 다르게 읽힌 것.
pub(super) fn again(e: &Item, els: &[(u32, Item)], by: i32) -> Option<Item> {
    let like = |f: &dyn Fn(&Item) -> bool| els.iter().map(|(_, x)| x).filter(|x| x.photo && x.kind == e.kind && f(x)).collect::<Vec<_>>();
    let same = like(&|x| x.name == e.name);
    match same[..] { [one] if !e.twin || near(one, e, by) => return Some(one.clone()), _ => {} }
    let same = if same.is_empty() { like(&|x| x.names.iter().any(|t| super::droid::same_word(t, &e.name))) } else { same };
    match same.into_iter().filter(|x| near(x, e, by)).collect::<Vec<_>>()[..] { [one] => Some(one.clone()), _ => None }
}

/// 그 자리의 모양에 이름을 붙이고, 다음부터 그것을 가리킬 줄을 돌려준다. `px`는 화면의 자리를 사진의 자리로 바꾼다.
pub(super) fn call_it(app: &str, name: &str, items: &[Item], pic: &Pic, px: impl Fn(i32, i32) -> (i32, i32), (x, y): (i32, i32)) -> R<(String, Option<String>)> {
    let name = squeeze(name.trim(), 60);
    let e = items.iter().filter(|e| x >= e.at[0] - 12 && x < e.at[2] + 12 && y >= e.at[1] - 12 && y < e.at[3] + 12)
        .min_by_key(|e| (e.at[2] - e.at[0]) as i64 * (e.at[3] - e.at[1]) as i64).ok_or("그 자리에 이름을 붙일 모양이 없음")?;
    let ((l, t), (r, b)) = (px(e.at[0], e.at[1]), px(e.at[2], e.at[3]));
    Names::of(app).put(&name, pic.stamp([l, t, r, b]).ok_or("그 자리에 이름을 붙일 모양이 없음")?)?;
    if name.is_empty() { return Ok(("이름을 지움".into(), None)); }
    Ok((format!("\"{name}\"(으)로 기억함"), Some(format!("{} \"{}\"", e.kind, crate::pick::escape(&name)))))
}

/// 남겨 둔 폰 화면 하나에서 읽은 것. 도는 중에 읽는 것과 똑같이 읽고 똑같이 찾는다.
pub struct Still(Vec<(u32, Item)>);

impl Still {
    pub fn read(jpg: &[u8], app: &str) -> R<Still> { Ok(Still(pictured(&Pic::open(jpg)?, 1.0, &Names::of(app))?.into_iter().map(|e| (0, e)).collect())) }
    pub fn shows(&self, p: &Pick) -> bool { any(p, &self.0) }
    pub fn lines(&self) -> Vec<&str> { self.0.iter().map(|(_, e)| e.line.as_str()).collect() }
}

pub(super) const NO_AS: &str = "as는 글자가 안 읽히는 화면에서만 씀. 여기서는 요소 번호로 충분함";

/// PC의 창에서 찍은 것과, 그 창이 화면에서 있던 자리.
pub(super) struct Taken { w: Hwnd, pic: Pic, at: (i32, i32), items: Vec<Item> }

/// 창을 읽은 것. 요소를 알려 주지 않으면 `pics`에 사진에서 읽은 것이, 그것도 못 했으면 까닭이 있다.
pub(super) struct View { pub els: Vec<(u32, El)>, pub pics: Option<R<Vec<(u32, Item)>>> }

impl View {
    pub(super) fn items(&self) -> &[(u32, Item)] { match &self.pics { Some(Ok(v)) => v, _ => &[] } }
    pub(super) fn shows(&self, p: &Pick) -> bool { replay::shown(&self.els, p) || any(p, self.items()) }
    pub(super) fn says(&self, low: &str) -> bool { self.items().iter().any(|(_, e)| says(e, low)) }
    /// 달라졌는지 견줄 줄. 사진에서 읽는 창이면 요소는 창틀뿐이라 뺀다
    pub(super) fn lines(&self) -> HashMap<u32, String> {
        self.els.iter().filter(|(_, e)| self.pics.is_none() && e.useful(false)).map(|(n, e)| (*n, e.line())).chain(self.items().iter().map(|(n, e)| (*n, e.line.clone()))).collect()
    }
}

fn app(w: Hwnd) -> String { exe(w).to_lowercase().trim_end_matches(".exe").to_string() }

impl Worker {
    pub(super) fn view(&mut self, w: Hwnd, settle: bool) -> R<View> {
        let els = self.read(w)?;
        let title = win::title(w);
        let bare = !els.iter().any(|(_, e)| e.useful(false) && (e.screen.is_some() || e.kind_name() == "edit"
            || (!e.name.is_empty() || e.value.as_ref().is_some_and(|v| !v.is_empty())) && e.name != title && !FRAME.contains(&e.name.to_lowercase().as_str())));
        let pics = bare.then(|| self.picture(w, settle));
        Ok(View { els, pics })
    }

    /// 창과 거기서 펼쳐진 목록을 찍어 읽는다. 자리는 화면의 것이다.
    fn picture(&mut self, w: Hwnd, settle: bool) -> R<Vec<(u32, Item)>> {
        let names = Names::of(&app(w));
        let old = std::mem::take(&mut self.taken);
        if self.pics.len() > 30_000 { self.pics.clear(); self.pic_refs.clear(); }
        let mut out = vec![];
        for p in win::popups(w).into_iter().chain([w]) {
            if win::hides(p) { if p == w { return Err("찍기를 막아 둔 창이라 무엇이 있는지 알 수 없음".into()); } continue; }
            let (r, t) = (win::rect(p), Instant::now());
            let mut pic = match crate::shot::picture(p) { Ok(v) => v, Err(_) if p != w => continue, Err(e) => return Err(e) };
            while settle && t.elapsed() < Duration::from_secs(1) {
                sleep(120);
                let next = crate::shot::picture(p)?;
                let still = next.still(&pic);
                pic = next;
                if still { break; }
            }
            // 그대로면 다시 읽지 않는다. 글이 나타나기를 기다리거나 누르기 직전에 볼 때 그렇다
            let same = old.iter().find(|t| t.w == p && t.at == (r.left, r.top) && t.pic.same(&pic)).map(|t| t.items.clone());
            let known = same.is_some();
            let mut items = match same { Some(v) => v, None if pic.blank() => vec![], None => pictured(&pic, 1.0, &names)? };
            if !known { for e in &mut items {
                e.at = [e.at[0] + r.left, e.at[1] + r.top, e.at[2] + r.left, e.at[3] + r.top];
            } }
            // 제목 줄은 요소로 읽힌다
            if let Some(c) = win::body(p) { items.retain(|e| { let (x, y) = e.center(); x >= c.left && x < c.right && y >= c.top && y < c.bottom }); }
            for e in &items {
                let n = *self.pic_refs.entry((p, e.node)).or_insert_with(|| { let n = self.next_ref; self.next_ref += 1; n });
                self.pics.insert(n, (p, e.clone()));
                out.push((n, e.clone()));
            }
            self.taken.push(Taken { w: p, pic, at: (r.left, r.top), items });
        }
        Ok(out)
    }

    /// 누르기 직전에 다시 읽어, 요소를 알려 주지 않는 창이면 그 자리에 무엇이 있는지. 읽히는 창이면 그 이름만.
    pub(super) fn photo_under(&mut self, spot: &mut Spot) -> R<Result<Item, Told>> {
        let (w, el) = match spot { Spot::El(e) => return Ok(Err(self.uia()?.told(e)?)), Spot::At(w, ..) => (*w, None), Spot::Pic(w, e) => (*w, Some((**e).clone())) };
        let main = self.main_of(w);
        let t = Instant::now();
        loop {
            let v = self.view(main, false)?;
            let items = match v.pics { None if el.is_some() => return Err(LOST.into()), None => { let (_, x, y) = self.locate(spot)?; return Ok(Err(self.told_at(&v.els, x, y)?)); } Some(r) => r.map_err(|e| format!("무엇을 누르는지 볼 수 없음. {e}"))? };
            let el = match &el { None => None, Some(e) => match again(e, &items, 20) {
                Some(now) => { *spot = Spot::Pic(w, Box::new(now.clone())); Some(now) }
                None if t.elapsed() > Duration::from_secs(1) => return Err(LOST.into()),
                None => { sleep(100); continue }
            } };
            let (_, x, y) = self.locate(spot)?;
            let edge = self.taken.iter().find(|t| t.w == w).and_then(|t| t.pic.button(x - t.at.0, y - t.at.1).map(|b| [b[0] + t.at.0, b[1] + t.at.1, b[2] + t.at.0, b[3] + t.at.1]));
            let list: Vec<Item> = items.into_iter().map(|(_, e)| e).collect();
            return under(&list, edge, el, (x, y)).map(Ok);
        }
    }

    pub(super) fn photo_name(&mut self, w: Hwnd, name: &str, at: (i32, i32)) -> R<String> {
        let t = self.taken.iter().find(|t| t.w == w).ok_or(NO_AS)?;
        let (m, line) = call_it(&app(w), name, &t.items, &t.pic, |x, y| (x - t.at.0, y - t.at.1), at)?;
        self.named = line;
        // 붙인 이름으로 다시 읽게
        self.taken.clear();
        Ok(m)
    }

    pub(super) fn photo_gate(&mut self, names: &[String], w: Hwnd) -> R<()> {
        match strictest(names, |n| self.pol.gate_read(n))? { Some(n) => { let what = self.pol.mend(n); self.ask(&what, w) } None => Ok(()) }
    }

    /// 줄로 가리킨 것을 사진에서 읽은 것들에서 찾는다.
    pub(super) fn photo_find(&mut self, p: &Pick, v: &View) -> Option<R<(Hwnd, Item)>> {
        let items = v.items();
        (!items.is_empty()).then(|| one(p, items).and_then(|i| self.pics.get(&items[i].0).cloned().ok_or(LOST.into())))
    }

    /// 번호로 가리킨 것을, 저장할 수 있는 줄로.
    pub(super) fn photo_line_of(&self, n: u32) -> Option<(String, Hwnd)> {
        let (w, list) = &self.me.photo;
        Some((Pick::of(&seen(list), list.iter().position(|(k, _)| *k == n)?), *w))
    }
}

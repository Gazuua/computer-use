//! 조작하는 폰. 폰 앱은 화면의 요소를 그대로 보내고 시킨 것만 누른다. 무엇을 보여 주고 무엇을 승인받을지는 여기서 정한다.
use super::photo::{NO_AS, again, call_it, mended, near, pictured, under};
use super::ready::{FILLING, LOADING, Look, PASSING, Ready};
use super::rounds::Done;
use super::*;
use crate::eye::{self, Names, Pic};
use crate::pick::Seen;
use crate::proto::Lines;
use serde_json::{Value, json};

const MOVED_LINES: usize = 200;
const TAP: u64 = 60;
const HOLD: u64 = 700;
const LOST: &str = "화면이 바뀌어 그 요소가 없음. look을 다시 하세요";

pub(super) type Els = Vec<(u32, Item)>;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Item {
    pub(super) node: u64,
    /// 누르기를 받는 요소. 없으면 그 자리를 손가락으로 누른다
    pub(super) act: Option<u64>,
    pub(super) long: Option<u64>,
    /// 이것을 품은, 밀 수 있는 목록
    pub(super) roll: Option<u64>,
    pub(super) kind: &'static str,
    pub(super) name: String,
    /// 보이는 글, 읽어 주는 이름, 안에 든 글. 승인은 가장 엄한 쪽을 따른다
    pub(super) names: Vec<String>,
    pub(super) value: String,
    pub(super) secret: bool,
    /// 키보드 초점이 있는지. 단추에 있으면 Enter가 그것을 누른다
    pub(super) focused: bool,
    pub(super) line: String,
    pub(super) at: [i32; 4],
    /// 사진에서 읽었다
    pub(super) photo: bool,
    /// 이름이 같은 것이 화면에 또 있다
    pub(super) twin: bool,
}

impl Item {
    pub(super) fn center(&self) -> (i32, i32) { ((self.at[0] + self.at[2]) / 2, (self.at[1] + self.at[3]) / 2) }
}

#[derive(Default)]
pub(super) struct Screen {
    app: String,
    pub(super) pkg: String,
    title: String,
    keyboard: bool,
    rolls: Vec<u64>,
    items: Vec<Item>,
    /// 화면의 가로와 세로 길이
    wide: i32,
    tall: i32,
    /// 요소를 알려 주지 않아 사진에서 읽었다
    pub(super) photo: bool,
    /// 요소도 사진도 얻지 못한 까닭
    blind: Option<String>,
}

#[derive(Default)]
pub(super) struct Mob {
    refs: HashMap<u64, u32>,
    els: HashMap<u32, Item>,
    /// 마지막으로 읽은 사진과, 폰 화면에 견준 크기
    pic: Option<(Arc<Pic>, f64)>,
    /// 마지막으로 읽은 것과, 그것으로 정해도 되는지
    pub(super) ready: Ready,
    /// 요소를 알려 준 적이 있는 앱. 비어 보이면 막 뜨는 중이다
    speaks: Option<HashSet<String>>,
    /// 마지막으로 정말 움직인 목록과 그 방향. None이면 손가락으로 밀어서 움직였다
    rolled: Option<(Vec<u64>, bool, Option<u64>)>,
}

impl Mob {
    fn speaks(&mut self) -> &mut HashSet<String> {
        self.speaks.get_or_insert_with(|| std::fs::read_to_string(speaks_file()).unwrap_or_default().lines().map(str::to_string).collect())
    }

    /// 요소를 알려 주는 앱인지 적어 둔다. 엔진을 다시 켜도 첫 화면부터 기다릴 줄 알게.
    fn speak(&mut self, pkg: &str, yes: bool) {
        let all = self.speaks();
        if pkg.is_empty() || !(if yes { all.insert(pkg.into()) } else { all.remove(pkg) }) { return; }
        let mut v: Vec<&str> = all.iter().map(String::as_str).collect();
        v.sort_unstable();
        let file = speaks_file();
        let _ = file.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(file, v.join("\n"));
    }
}

fn speaks_file() -> PathBuf { PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("pc-engine").join("speaks.txt") }

/// 세션마다 따로 두는 것.
#[derive(Default)]
pub(super) struct Mine {
    /// 마지막으로 보여 준 화면
    seen: Vec<(u32, Item)>,
    now: Screen,
    scale: f64,
    /// 이번에 보낸 단계들을 시작할 때 화면이 보여 준 그대로인지 봤다
    sure: bool,
    /// 더해서 기억한 금액 (sum.rs)
    sum: Option<u64>,
    /// 새로 뜬 앱을 가려낼 때 견줄 것 (tidy.rs)
    before: Option<super::tidy::Before>,
}

/// 단계가 가리키는 것
enum On { El(Box<Item>), At(i32, i32), Screen }

/// 비밀번호를 누르는 숫자판인지: 숫자 열 개가 다 있고, 비밀번호를 묻는 글이 함께 있다.
/// 이보다 많으면 이름 없는 그림은 보여 주지 않는다. 게임 화면에서는 배경의 무늬가 수십 개씩 잡힌다
const NAMELESS: usize = 20;

/// 줄여서 보여 줄 이름 없는 그림의 수. 0이면 줄이지 않는다.
fn clutter(els: &[(u32, Item)]) -> usize {
    let n = els.iter().filter(|(_, e)| is_clutter(e)).count();
    if n > NAMELESS { n } else { 0 }
}

fn is_clutter(e: &Item) -> bool { e.photo && e.kind == "image" && e.name.is_empty() }

fn clutter_line(n: usize) -> String { format!("(이름 없는 그림 {n}개는 줄임. shot으로 보고 좌표로 누르세요)") }

/// 읽을 것이 없는 화면인지. 게임은 화면을 통째로 덮는 이름표 하나(「Game view」)만 알려 준다.
fn is_bare(items: &[Item], wide: i32, tall: i32) -> bool {
    let cover = |e: &Item| matches!(e.kind, "text" | "image") && e.name.chars().count() <= 30 && (e.at[2] - e.at[0]) as i64 * (e.at[3] - e.at[1]) as i64 * 10 >= wide as i64 * tall as i64 * 8;
    items.iter().all(|e| e.name.is_empty() && e.value.is_empty() && e.kind != "edit" || wide > 0 && cover(e))
}

pub(super) fn is_pin_pad(items: &[(u32, Item)]) -> bool {
    let digits: HashSet<&str> = items.iter().map(|(_, e)| e.name.as_str()).filter(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit()).collect();
    digits.len() == 10 && items.iter().any(|(_, e)| is_secret(&e.name) || e.name.contains("암호"))
}

/// 폰이 보낸 나무를 `look`에 보일 요소들로. 부모가 늘 자식보다 앞에 있다.
fn elements(v: &Value) -> Vec<Item> {
    let Some(nodes) = v["nodes"].as_array() else { return vec![] };
    let s = |n: &Value, k: &str| n[k].as_str().map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
    let is = |n: &Value, c: char| n["f"].as_str().is_some_and(|f| f.contains(c));
    let up = |i: usize| nodes[i]["p"].as_u64().map(|p| p as usize).filter(|p| *p < i);
    let rect = |n: &Value| { let b = |i: usize| n["b"][i].as_i64().unwrap_or(0) as i32; [b(0), b(1), b(2), b(3)] };
    let full = v["w"].as_f64().unwrap_or(0.0) * v["h"].as_f64().unwrap_or(0.0);
    // 화면의 반을 넘는 것은 단추가 아니라 바탕이다. 안의 글을 삼키지 않게 한다
    let big = |n: &Value| { let r = rect(n); (r[2] - r[0]) as f64 * (r[3] - r[1]) as f64 > full * 0.5 };
    let press = |i: usize| is(&nodes[i], 'c') && !big(&nodes[i]);
    let above = |i: usize, f: &dyn Fn(usize) -> bool| { let mut at = up(i); while let Some(p) = at { if f(p) { return Some(p); } at = up(p); } None };

    // 줄 전체를 누르는 설정 화면: 스위치는 눌리지 않고 켜짐만 알린다
    let mark: Vec<Option<usize>> = (0..nodes.len()).map(|i| (is(&nodes[i], 'k') && !is(&nodes[i], 'c')).then(|| above(i, &press)).flatten()).collect();
    let live: Vec<bool> = (0..nodes.len()).map(|i| is(&nodes[i], 'E') || press(i) || is(&nodes[i], 'R') || is(&nodes[i], 'k') && mark[i].is_none()).collect();
    let label = |i: usize| { let t = s(&nodes[i], "t"); if t.is_empty() || is(&nodes[i], 'E') || is(&nodes[i], 'R') { s(&nodes[i], "d") } else { t } }; // 막대의 글은 값이다
    let (mut inner, mut on, mut busy) = (vec![Vec::<String>::new(); nodes.len()], vec![None; nodes.len()], vec![false; nodes.len()]);
    let mut owner = vec![None; nodes.len()];
    for i in 0..nodes.len() {
        if let Some(m) = mark[i] { on[m] = Some(is(&nodes[i], 'K')); }
        if live[i] { continue; }
        owner[i] = above(i, &|p| live[p]);
        let l = label(i);
        if let Some(o) = owner[i] && !l.is_empty() && !inner[o].contains(&l) { inner[o].push(l); }
    }

    for i in 0..nodes.len() {
        if live[i] && !(label(i).is_empty() && inner[i].is_empty()) && let Some(o) = above(i, &|p| live[p]) { busy[o] = true; }
    }

    let mut out = vec![];
    for (i, n) in nodes.iter().enumerate() {
        let (class, role, own, desc) = (s(n, "c"), s(n, "r"), label(i), s(n, "d"));
        let roll = if is(n, 'S') { Some(i) } else { above(i, &|p| is(&nodes[p], 'S')) };
        let id = |i: usize| nodes[i]["i"].as_u64().unwrap_or(0);
        let mut e = Item { node: id(i), roll: roll.map(id), at: rect(n), ..Item::default() };
        e.act = if press(i) { Some(e.node) } else { above(i, &press).map(id) };
        e.long = if is(n, 'l') { Some(e.node) } else { above(i, &|p| is(&nodes[p], 'l') && !big(&nodes[p])).map(id) };
        let item = is(n, 'i') || above(i, &|p| is(&nodes[p], 'i')).is_some_and(|p| above(i, &press).is_none_or(|a| a < p));
        if !live[i] {
            if owner[i].is_some() || own.is_empty() { continue; }
            e.kind = if is(n, 'H') { "header" } else if class.contains("Image") { "image" } else { "text" };
            e.name = squeeze(&own, 1000);
        } else {
            let role = role.to_lowercase();
            e.kind = if is(n, 'E') { "edit" } else if class.contains("RadioButton") { "radio" }
                else if is(n, 'k') || on[i].is_some() || class.ends_with("Switch") { "check" } else if is(n, 'R') { "slider" } else if class.contains("Spinner") { "combo" }
                else if role.contains("링크") || role.contains("link") { "link" } else if role == "탭" || role == "tab" || class.contains("TabView") || class.ends_with("$Tab") { "tab" }
                else if class.ends_with("Button") { "button" } else if item { "item" } else { "button" };
            let all = inner[i].join(", ");
            e.names = [own.clone(), desc, all.clone()].into_iter().filter(|t| !t.is_empty()).collect();
            e.names.dedup();
            e.name = squeeze(&if e.kind == "edit" { [s(n, "h"), own, if is(n, 'T') { s(n, "t") } else { String::new() }].into_iter().find(|t| !t.is_empty()).unwrap_or_default() } else if own.is_empty() { all } else { own }, 200);
            e.focused = is(n, 'f');
            // 이름 있는 단추들을 품기만 한 껍데기
            if e.name.is_empty() && busy[i] && e.kind != "edit" { continue; }
            e.secret = e.kind == "edit" && (is(n, 'P') || is_secret(&format!("{} {} {}", e.name, s(n, "d"), s(n, "v").replace('_', " "))));
            e.value = match e.kind { "edit" if !is(n, 'T') && !e.secret => squeeze(&s(n, "t"), 1000), "slider" => { let t = s(n, "s"); if t.is_empty() { s(n, "g") } else { t } } _ => String::new() };
        }
        let mut l = e.kind.to_string();
        if !e.name.is_empty() { l += &format!(" \"{}\"", e.name); }
        else {
            let v = s(n, "v");
            let hint = if !v.is_empty() { v } else if e.kind == "edit" { String::new() } else { class.clone() };
            if !hint.is_empty() { l += &format!(" [이름 없음: {}]", squeeze(&hint, 40)); }
        }
        if e.secret { l += " [비밀번호]"; }
        if !e.value.is_empty() && e.value != e.name { l += &format!(" = \"{}\"", e.value); }
        if is(n, 'K') || on[i] == Some(true) { l += " [켜짐]"; }
        if is(n, 's') { l += " [선택]"; }
        if e.kind == "edit" && is(n, 'f') { l += " [포커스]"; }
        if live[i] && is(n, 'D') { l += " [비활성]"; }
        e.line = l;
        out.push(e);
    }
    out
}

/// 화면을 밀 때 쓸 틀. 가장 큰 것과, 그 안에서 반 넘게 차지하는 것들을 바깥부터.
fn rolls(v: &Value) -> Vec<u64> {
    let Some(nodes) = v["nodes"].as_array() else { return vec![] };
    let area = |i: usize| { let b = |k: usize| nodes[i]["b"][k].as_i64().unwrap_or(0); (b(2) - b(0)) * (b(3) - b(1)) };
    let all: Vec<usize> = (0..nodes.len()).filter(|i| nodes[*i]["f"].as_str().is_some_and(|f| f.contains('S'))).collect();
    let Some(most) = all.iter().map(|i| area(*i)).max() else { return vec![] };
    let inside = |mut i: usize, top: usize| { while let Some(p) = nodes[i]["p"].as_u64().map(|p| p as usize).filter(|p| *p < i) { if p == top { return true; } i = p; } false };
    let mut out: Vec<usize> = vec![];
    for i in all { if out.last().map_or(area(i) == most, |o| area(i) * 2 > most && inside(i, *o)) { out.push(i); } }
    out.into_iter().filter_map(|i| nodes[i]["i"].as_u64()).collect()
}

/// 목록이 그쪽으로 밀렸는지. `rolls`는 밀어 본 목록들이다. 그대로 있는 머리줄과 아래 단추, 목록 안에서 옆으로 따로 넘어가는 줄은 치지 않는다.
/// 제목이 다시 펴지며 거꾸로 움직이는 앱이 있어 방향도 본다.
fn moved(was: &[Item], now: &[Item], rolls: &[u64], down: bool) -> bool {
    if now.iter().any(|e| e.photo) { return moved_photo(was, now, down); }
    let own = now.iter().any(|e| e.roll.is_some_and(|r| rolls.contains(&r)));
    let list = |v: &[Item]| -> Vec<(String, [i32; 4], usize)> {
        v.iter().filter(|e| e.roll.is_some_and(|r| !own || rolls.contains(&r))).map(|e| (e.line.clone(), e.at, e.name.chars().count().clamp(1, 20))).collect()
    };
    let (was, now) = (list(was), list(now));
    let count = |v: &[(String, [i32; 4], usize)], l: &str| v.iter().filter(|r| r.0 == l).count();
    // 긴 이름일수록 믿는다. 「광고」처럼 여럿 있는 글은 다른 자리의 것을 같은 것으로 보게 된다
    let (mut right, mut back, mut fresh, mut still) = (0, 0, 0, 0);
    for (l, at, weight) in &now {
        let far = |b: &[i32; 4]| [at[1] - b[1], at[3] - b[3], at[0] - b[0], at[2] - b[2]].into_iter().max_by_key(|d| d.abs()).unwrap_or(0);
        let old: Vec<i32> = was.iter().filter(|r| r.0 == *l).map(|r| far(&r.1)).collect();
        if old.is_empty() { fresh += weight; }
        else if old.iter().any(|d| d.abs() <= 8) { still += weight; }
        // 화면 끝에 걸린 것은 잘려 보여서 한쪽 끝만 움직인다
        else if old.len() == 1 && count(&now, l) == 1 { if (old[0] < 0) == down { right += weight; } else { back += weight; } }
    }
    // 화면 끝에서 잘린 것은 이름도 달라져 새것으로 보인다. 자리를 옮긴 것이 너무 적으면 새것이 얼마나 되는지로 정한다
    if (right + back) * 2 >= fresh.max(1) { right > back } else { fresh > still }
}

/// 사진에서는 무엇이 목록에 들었는지 모른다. 옆으로 넘어가는 광고는 밀린 것이 아니다.
fn moved_photo(was: &[Item], now: &[Item], down: bool) -> bool {
    let mut steps: Vec<i32> = vec![];
    for e in now {
        let mut old = was.iter().filter(|w| w.line == e.line);
        if let (Some(b), None) = (old.next(), old.next()) { steps.push([e.at[1] - b.at[1], e.at[3] - b.at[3]].into_iter().max_by_key(|d| d.abs()).unwrap_or(0)); }
    }
    let went: Vec<bool> = steps.iter().filter(|d| d.abs() > 8).map(|d| (*d < 0) == down).collect();
    if went.len() > 1 { return went.iter().filter(|w| **w).count() * 2 > went.len(); }
    // 카드마다 같은 글이 있어 자리까지 봐야 그대로인지 안다
    let stay = now.iter().filter(|e| was.iter().any(|w| w.line == e.line && (e.at[1] - w.at[1]).abs() <= 8)).count();
    stay * 2 < now.len()
}

pub(super) fn seen(els: &[(u32, Item)]) -> Vec<Seen<'_>> {
    els.iter().map(|(_, e)| Seen { kind: e.kind, name: &e.name, value: &e.value, line: &e.line }).collect()
}

/// 같은 줄도 화면이 뜨는 때에 따라 단추로도 항목으로도 읽힌다. 둘은 같은 것으로 친다.
fn plain(kind: &str) -> &str { if kind == "item" { "button" } else { kind } }

pub(super) fn one(p: &Pick, els: &[(u32, Item)]) -> Result<usize, String> {
    let all = seen(els);
    p.one(&all).or_else(|e| p.swapped().filter(|_| !p.any(&all)).and_then(|q| q.one(&all).ok()).ok_or(e)).or_else(|e| {
        let again = misread(p, els);
        if again.is_empty() { return Err(e); }
        p.one(&seen(&again))
    })
}

/// 사진에서 읽은 글은 볼 때마다 조금 다르게 읽힐 수 있다. 찾는 이름과 한두 낱자만 다른 것을 그 이름으로 고쳐 본다.
fn misread(p: &Pick, els: &[(u32, Item)]) -> Vec<(u32, Item)> {
    let Some(name) = p.said().filter(|_| els.iter().any(|(_, e)| e.photo) && !p.any(&seen(els))) else { return vec![] };
    els.iter().map(|(n, e)| (*n, if e.photo && e.names.iter().any(|t| same_word(t, name)) { Item { name: name.into(), ..e.clone() } } else { e.clone() })).collect()
}

pub(super) fn any(p: &Pick, els: &[(u32, Item)]) -> bool {
    let all = seen(els);
    p.any(&all) || p.swapped().is_some_and(|q| q.any(&all)) || p.any(&seen(&misread(p, els)))
}

/// 다른 앱에서 나올 때 「뒤로」를 누르는 수와 거기에 쓰는 시간. 안 되면 하던 앱을 연다
const BACKS: u32 = 3;
const LEAVING: Duration = Duration::from_secs(3);
/// each가 끝을 찾으며 미는 화면 수
const SCREENS: u32 = 40;
const AWAY: &str = "on에 적은 화면이 아니라서 누르지 않고 멈춤";

/// 그것과, 같은 줄에 나란히 있는 글. 목록의 단추는 제 이름만으로는 어느 것인지 모른다. 왼쪽에 있으면 왼쪽 것만 본다.
fn beside(items: &[Item], e: &Item) -> Vec<String> {
    let (y, by) = (e.center().1, (e.at[3] - e.at[1]) * 3 / 2);
    let row: Vec<&Item> = items.iter().filter(|x| x.node != e.node && !x.name.is_empty() && !x.secret && (x.center().1 - y).abs() <= by).collect();
    let left: Vec<&Item> = row.iter().copied().filter(|x| x.at[2] <= e.at[0]).collect();
    if left.is_empty() { row } else { left }.into_iter().chain([e]).map(|x| x.name.clone()).collect()
}

/// `each`로 고를 것: `want`에 맞고, 옆에 `only`가 있으며 `not`이 없고, `below`에서 아래로 화면 높이의 `within`% 안에 있는 것.
struct Row { want: Pick, only: Vec<Pick>, not: Vec<Pick>, below: Vec<Pick>, within: u32 }

/// 누르고 돌아온 자리에 그 줄은 그대로인데 단추만 없어졌는지. 다 한 것이다.
fn is_over(els: &[(u32, Item)], want: &Pick, d: &Done, tall: i32) -> bool {
    let near: Vec<(u32, Item)> = els.iter().filter(|(_, e)| (e.center().1 - d.y).abs() <= tall / 25).cloned().collect();
    let Some((_, row)) = d.names.split_last().filter(|(_, row)| !row.is_empty()) else { return false };
    row.iter().all(|n| near.iter().any(|(_, e)| e.name == *n || eye::alike(&e.name, n))) && !any(want, &near)
}

/// 고를 것 가운데 `done`에 없는 맨 위의 것.
fn next_of(els: &[(u32, Item)], Row { want, only, not, below, within }: &Row, done: &[&[String]], tall: i32) -> Option<usize> {
    let tops: Vec<i32> = els.iter().enumerate().filter(|(i, _)| below.iter().any(|p| any(p, &els[*i..*i + 1]))).map(|(_, (_, e))| e.center().1).collect();
    let items: Vec<Item> = els.iter().map(|(_, e)| e.clone()).collect();
    let mut hits: Vec<usize> = (0..els.len()).filter(|i| any(want, &els[*i..*i + 1])).collect();
    // 화면 아래에 걸쳐 옆의 글이 잘렸을 수 있는 것은 더 밀고 나서 본다
    hits.retain(|i| { let e = &items[*i]; e.center().1 + (e.at[3] - e.at[1]) * 2 < tall });
    if !below.is_empty() { hits.retain(|i| tops.iter().any(|t| (1..=tall * *within as i32 / 100).contains(&(items[*i].center().1 - t)))); }
    hits.sort_by_key(|i| (items[*i].at[1], items[*i].at[0]));
    hits.into_iter().find(|i| {
        let row = beside(&items, &items[*i]);
        let near: Vec<(u32, Item)> = els.iter().filter(|(_, x)| row.contains(&x.name) && (x.center().1 - items[*i].center().1).abs() <= (items[*i].at[3] - items[*i].at[1]) * 3 / 2).cloned().collect();
        (only.is_empty() || only.iter().any(|p| any(p, &near))) && !not.iter().any(|p| any(p, &near)) && !done.iter().any(|d| same_row(d, &row))
    })
}

/// 읽을 때마다 조금 다르게 읽히는 것은 같은 것으로 친다. 다른 것을 같다고 하면 하나를 거를 뿐이고, 같은 것을 다르다고 하면 두 번 누른다.
fn same_row(a: &[String], b: &[String]) -> bool { a == b || a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a == b || eye::alike(a, b)) }

/// 잘못 읽은 것까지 같은 이름으로 볼지. 사람 이름 같으면 똑같을 때만. 「김민수」와 「김민주」는 낱자 하나 차이다.
pub(super) fn same_word(read: &str, name: &str) -> bool {
    const VERBS: [&str; 18] = ["받기", "닫기", "보기", "쓰기", "찾기", "넣기", "빼기", "담기", "열기", "끄기", "켜기", "하기", "주기", "사기", "팔기", "접기", "걷기", "듣기"];
    const FAMILY: &str = "김이박최정강조윤장임한오서신권황안송전홍유고문양손배백허남심노하곽성차주우구민류나진지엄채원천방공현함변염여추도소석선설마길연위표명기반왕금옥육인맹제모";
    let t = eye::squash(name);
    // 「받기」와 「닫기」도 낱자 하나 차이다. 둘 다 단추에 흔한 말이면 잘못 읽은 것이 아니라 다른 단추다
    let verb = |t: &str| { let v: Vec<char> = t.chars().collect(); let w: String = v[v.len().saturating_sub(2)..].iter().collect(); VERBS.contains(&w.as_str()).then_some(w) };
    if let (Some(a), Some(b)) = (verb(&eye::squash(read)), verb(&t)) && a != b { return false; }
    let person = t.chars().count() == 3 && t.chars().all(|c| ('가'..='힣').contains(&c)) && t.chars().next().is_some_and(|c| FAMILY.contains(c));
    if person { eye::squash(read) == t } else { eye::alike(read, name) }
}

/// 같은 줄에 있던 것과 하나도 겹치지 않으면 다른 줄이다. 금액과 숫자는 줄마다 같을 수 있고 누르면 바뀌기도 해서 치지 않는다.
fn other_row(was: &[String], now: &[String], own: &str) -> bool {
    let tell = |v: &[String]| v.iter().filter(|t| *t != own && !is_money(t) && t.chars().any(char::is_alphabetic)).cloned().collect::<Vec<_>>();
    let (was, now) = (tell(was), tell(now));
    !was.is_empty() && !now.is_empty() && !was.iter().any(|w| now.contains(w))
}

/// 글로 찾을 때. 사진에서 다르게 읽힌 것도 본다.
pub(super) fn says(e: &Item, low: &str) -> bool {
    e.line.to_lowercase().contains(low) || e.photo && e.names.iter().any(|t| t.to_lowercase().contains(low) || eye::ends_like(t, low))
}

impl Worker {
    pub(super) fn droid(&mut self, op: &str, args: Value) -> R<Value> {
        let r = self.link_phone.call(op, args, Duration::from_secs(15)).map(|(v, _)| v);
        if !["tree", "state"].contains(&op) { self.mob.ready.did(op); }
        r
    }

    // 최근 앱 화면을 다루는 쪽(tidy.rs)이 쓴다
    pub(super) fn droid_shown(&mut self) -> &mut Screen { &mut self.me.mob.now }
    pub(super) fn droid_screen(&self) -> &Screen { &self.me.mob.now }
    pub(super) fn droid_items(&self) -> &[Item] { &self.me.mob.now.items }
    pub(super) fn droid_size(&self) -> (i32, i32) { (self.me.mob.now.wide, self.me.mob.now.tall) }
    pub(super) fn droid_key(&mut self, key: &str) -> R<()> { self.droid("key", json!({ "key": key })).map(|_| ()) }
    /// 지금 앞에 있는 앱. 화면을 읽지 않아 빠르다
    pub(super) fn droid_front(&mut self) -> R<String> { Ok(self.droid("state", json!({}))?["pkg"].as_str().unwrap_or("").into()) }
    pub(super) fn droid_before(&mut self) -> &mut Option<super::tidy::Before> { &mut self.me.mob.before }

    pub(super) fn droid_sum(&mut self) -> &mut Option<u64> { &mut self.me.mob.sum }

    pub(super) fn droid_host(&self) -> String { format!("폰 · {}", self.me.mob.now.pkg) }

    fn droid_head(&self) -> String {
        let s = &self.me.mob.now;
        let title = if s.title.is_empty() || s.title == s.app { s.app.clone() } else { format!("{} · {}", s.app, s.title) };
        format!("phone \"{}\" {}{}{}", squeeze(&title, 80), s.pkg, if s.keyboard { " [자판 열림]" } else { "" }, if s.photo { " [사진에서 읽음]" } else { "" })
    }

    /// 목록에 넣을 한 줄. 등록한 폰이 없으면 아무것도 넣지 않는다.
    pub(super) fn droid_line(&mut self) -> Option<String> {
        if !self.link_phone.known() { return None; }
        if !self.link_phone.up() { return Some("phone [끊김]".into()); }
        // 다른 세션이 폰을 쓰는 중이면 기다리지 않는다
        Some(match self.link_phone.try_call("state", json!({}), Duration::from_secs(4)) {
            None => "phone [조작 중]".into(),
            Some(Ok((v, _))) => {
                let s = |k: &str| v[k].as_str().unwrap_or("");
                let state = [("locked", " [잠김]"), ("off", " [화면 꺼짐]"), ("paused", " [사용자가 멈춤]"), ("lent", " [사용자가 쓰는 중]")].iter().filter(|(k, _)| v[*k] == true).map(|(_, t)| *t).collect::<String>();
                format!("phone \"{}\" {}{state}", squeeze(s("app"), 80), s("pkg"))
            }
            Some(Err(e)) => format!("phone [{e}]"),
        })
    }

    // ---- 보기 ----

    /// 지금 화면을 읽는다. 멎었는지는 ready.rs가 본다. `settle`이면 폰이 소식이 멎기를 기다렸다가 답한다.
    pub(super) fn droid_read(&mut self, settle: bool) -> R<Els> {
        let mut v = self.droid("tree", json!({ "settle": settle }))?;
        let size = |k: &str| v[k].as_i64().unwrap_or(0) as i32;
        let (wide, tall) = (size("w"), size("h"));
        let bare = |items: &[Item]| is_bare(items, wide, tall);
        let mut items = elements(&v);
        let t = Instant::now();
        // 앱을 막 열면 잠깐 비어 있다. 그때 사진에서 읽으면 느리고 뜨는 화면을 읽게 된다
        while bare(&items) && t.elapsed() < LOADING && v["pkg"].as_str().is_some_and(|p| self.mob.speaks().contains(p)) {
            halted()?;
            sleep(100);
            v = self.droid("tree", json!({ "settle": settle }))?;
            items = elements(&v);
        }
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        if v["hidden"] == true { return Err("폰에 승인 앱이나 「폰 조작」 앱이 떠 있음. 그 화면은 보지도 누르지도 않음. key home으로 나갈 수 있음".into()); }
        if self.mob.els.len() > 30_000 { self.mob.els.clear(); self.mob.refs.clear(); }
        let (pkg, mut photo, mut blind) = (s("pkg"), false, None);
        if !bare(&items) { self.mob.speak(&pkg, true); }
        else if !pkg.is_empty() {
            self.mob.speak(&pkg, false);
            match self.droid_picture(&pkg) { Ok(v) => (items, photo) = (v, true), Err(e) => blind = Some(e) }
        }
        let mut out = Vec::with_capacity(items.len());
        for e in &items {
            let n = *self.mob.refs.entry(e.node).or_insert_with(|| { let n = self.next_ref; self.next_ref += 1; n });
            out.push((n, e.clone()));
        }
        self.me.mob.now = Screen { app: s("app"), pkg, title: s("title"), keyboard: v["ime"] == true, rolls: if photo { vec![] } else { rolls(&v) }, items, wide: v["w"].as_i64().unwrap_or(0) as i32, tall: v["h"].as_i64().unwrap_or(0) as i32, photo, blind };
        let pic = self.mob.pic.as_ref().filter(|_| photo).cloned();
        self.mob.ready.see(Look { at: Instant::now(), who: self.who.clone(), pkg: self.me.mob.now.pkg.clone(), els: out.clone(), pic }, settle && !photo);
        Ok(out)
    }

    /// 화면을 찍어 읽는다.
    fn droid_picture(&mut self, pkg: &str) -> R<Vec<Item>> {
        let (pic, k) = self.droid_snap()?;
        let items = pictured(&pic, k, &Names::of(pkg))?;
        self.mob.pic = Some((Arc::new(pic), k));
        Ok(items)
    }

    fn droid_snap(&mut self) -> R<(Pic, f64)> {
        let (v, jpg) = self.droid_take(2316)?;
        if v["black"] == true { return Err("검게 나옴. 이 앱은 화면 찍기를 막음".into()); }
        Ok((Pic::open(&jpg)?, v["scale"].as_f64().filter(|k| *k > 0.0).unwrap_or(1.0)))
    }

    fn droid_take(&self, max: u32) -> R<(Value, Vec<u8>)> {
        let t = Instant::now();
        loop {
            match self.link_phone.call("shot", json!({ "max": max }), Duration::from_secs(20)) {
                // 안드로이드는 잇달아 찍는 것을 막는다
                Err(e) if e.contains("찍지 못함 (3)") && t.elapsed() < Duration::from_secs(3) => sleep(350),
                r => return r,
            }
        }
    }

    /// 사진에서 읽은 화면의 그 자리에 무엇이 있는지. 단추의 빈 곳을 눌러도 안의 글이 이름이 된다.
    fn droid_under(&self, el: Option<Item>, (x, y): (i32, i32)) -> R<Item> {
        let edge = self.mob.pic.as_ref().and_then(|(p, k)| p.button((x as f64 * k) as i32, (y as f64 * k) as i32).map(|b| b.map(|v| (v as f64 / k) as i32)));
        under(&self.me.mob.now.items, edge, el, (x, y))
    }

    /// 그 자리의 모양에 이름을 붙인다.
    fn droid_name(&mut self, name: &str, at: (i32, i32)) -> R<String> {
        if !self.me.mob.now.photo { return Err(NO_AS.into()); }
        let (p, k) = self.mob.pic.as_ref().ok_or(NO_AS)?;
        let (m, line) = call_it(&self.me.mob.now.pkg, name, &self.me.mob.now.items, p, |x, y| ((x as f64 * k).round() as i32, (y as f64 * k).round() as i32), at)?;
        self.named = line;
        Ok(m)
    }

    fn droid_keep(&mut self, els: &[(u32, Item)]) {
        for (n, e) in els { self.mob.els.insert(*n, e.clone()); }
        self.me.mob.seen = els.to_vec();
    }

    fn droid_page(&self, els: &[(u32, Item)], find: Option<&str>, max: usize) -> String {
        let q = find.map(str::to_lowercase);
        let hide = if q.is_none() { clutter(els) } else { 0 };
        let list: Vec<String> = els.iter().filter(|(_, e)| hide == 0 || !is_clutter(e)).filter(|(_, e)| q.as_ref().is_none_or(|q| says(e, q))).map(|(n, e)| format!("p{n} {}", e.line)).collect();
        let mut out = vec![self.droid_head()];
        if list.is_empty() {
            out.push(match (&q, &self.me.mob.now.blind) { (Some(_), _) => "맞는 요소 없음".into(), (_, Some(why)) => format!("보이는 요소 없음. {why}"), _ => "보이는 요소 없음. shot으로 확인하세요".into() });
        }
        let more = list.len().saturating_sub(max);
        out.extend(list.into_iter().take(max));
        if more > 0 { out.push(format!("… {more}개 더 있음. --find로 좁히세요")); }
        if hide > 0 { out.push(clutter_line(hide)); }
        out.join("\n")
    }

    pub(super) fn droid_look(&mut self, find: Option<&str>) -> R<String> {
        let els = self.droid_read(false)?;
        self.droid_keep(&els);
        self.mob.ready.told();
        self.me.mob.sure = false;
        Ok(self.droid_page(&els, find, LOOK_LINES))
    }

    pub(super) fn droid_shot(&mut self, max: u32) -> R<(String, Vec<u8>)> {
        // 못 찍었으면 앞 사진의 좌표도 쓰지 않는다
        self.me.mob.scale = 0.0;
        self.droid_take(max.clamp(200, 2576)).map(|(v, jpg)| {
            self.me.mob.scale = v["scale"].as_f64().unwrap_or(1.0);
            (format!("phone {}x{}{}", v["w"], v["h"], if v["black"] == true { " · 검게 나옴. 이 앱은 화면 찍기를 막음" } else { "" }), jpg)
        })
    }

    /// 하고 난 뒤 바뀐 것.
    pub(super) fn droid_changes(&mut self, ok: bool) -> Vec<String> {
        let (app, title) = (self.me.mob.now.pkg.clone(), self.me.mob.now.title.clone());
        let old: HashMap<u32, String> = self.me.mob.seen.iter().map(|(n, e)| (*n, e.line.clone())).collect();
        let els = match self.droid_ready() { Ok(v) => v, Err(e) => return vec![e] };
        self.droid_keep(&els);
        self.mob.ready.told();
        self.me.mob.sure = false;
        let kept = els.iter().filter(|(n, _)| old.contains_key(n)).count();
        if old.is_empty() || app != self.me.mob.now.pkg || title != self.me.mob.now.title && kept * 2 < els.len() || kept * 4 < els.len() {
            return vec![self.droid_page(&els, None, MOVED_LINES)];
        }
        let hide = clutter(&els);
        let mut lines: Vec<String> = els.iter().filter(|(_, e)| hide == 0 || !is_clutter(e)).filter_map(|(n, e)| match old.get(n) {
            Some(o) if *o == e.line => None,
            Some(_) => Some(format!("~ p{n} {}", e.line)),
            None => Some(format!("+ p{n} {}", e.line)),
        }).collect();
        if old.len() > kept { lines.push(format!("- 사라진 요소 {}개", old.len() - kept)); }
        if lines.is_empty() { return vec![if ok { "화면 변화 없음. 눌렀는데 그대로면 \"mouse\":true로 (손가락으로 누름)" } else { "화면 변화 없음" }.into()]; }
        let more = lines.len().saturating_sub(DIFF_LINES);
        lines.truncate(DIFF_LINES);
        if more > 0 { lines.push(format!("… {more}개 더 바뀜. look으로 확인하세요")); }
        lines
    }

    // ---- 찾기 ----

    /// 승인하러 간 사이 승인 앱이 앞에 와 있다. 하던 앱으로 돌아간다.
    fn droid_return(&mut self) -> R<()> {
        if self.granted.is_none() || self.me.mob.now.pkg.is_empty() { return Ok(()); }
        if self.droid_app()? != self.me.mob.now.pkg { self.droid("open", json!({ "what": self.me.mob.now.pkg }))?; }
        Ok(())
    }

    /// 폰은 사용자도 쓴다. 보여 준 뒤에 다른 앱으로 넘어갔으면 누르거나 치지 않는다.
    fn droid_same(&mut self) -> R<()> {
        if self.me.mob.sure || self.granted.is_some() { return Ok(()); }
        if !self.me.mob.now.pkg.is_empty() {
            let v = self.droid_landed()?;
            if v["pkg"] != self.me.mob.now.pkg.as_str() && v["locked"] != true { return Err(format!("보고 난 뒤 폰이 다른 앱으로 바뀜: \"{}\" → \"{}\". 사용자가 쓰는 중일 수 있음. 이어서 하려면 open부터", self.me.mob.now.app, v["app"].as_str().unwrap_or(""))); }
        }
        self.me.mob.sure = true;
        Ok(())
    }

    /// 누르기 직전에 다시 읽어 아직 그것인지 본다. 목록은 같은 칸을 다른 내용으로 돌려쓴다.
    fn droid_fresh(&mut self, e: &Item) -> R<Item> {
        self.droid_return()?;
        let t = Instant::now();
        // 「담기」가 줄마다 있으면 이름만으로는 다른 상품의 것으로 바뀌었는지 모른다
        let shown: Vec<Item> = self.me.mob.seen.iter().map(|(_, x)| x.clone()).collect();
        let row = if shown.iter().filter(|x| x.kind == e.kind && x.name == e.name).count() > 1 && shown.iter().any(|x| x.node == e.node && x.at == e.at) { beside(&shown, e) } else { vec![] };
        let moved = |els: &Els, now: &Item| !row.is_empty() && other_row(&row, &beside(&els.iter().map(|(_, x)| x.clone()).collect::<Vec<_>>(), now), &e.name);
        loop {
            // 앱을 막 바꾸는 중에는 읽지 못할 수 있다
            let els = match self.droid_read(false) { Ok(v) => v, Err(x) if t.elapsed() > Duration::from_secs(2) => return Err(x), Err(_) => { sleep(200); continue } };
            if e.photo {
                if let Some(now) = again(e, &els, 48) { return Ok(now); }
                if t.elapsed() > Duration::from_secs(2) { return Err(LOST.into()); }
                sleep(150);
                continue;
            }
            if let Some((_, now)) = els.iter().find(|(_, x)| x.node == e.node && plain(x.kind) == plain(e.kind) && x.name == e.name) && !moved(&els, now) { return Ok(now.clone()); }
            let same: Vec<&Item> = els.iter().map(|(_, x)| x).filter(|x| plain(x.kind) == plain(e.kind) && x.line.strip_prefix(x.kind) == e.line.strip_prefix(e.kind)).collect();
            if let [one] = same[..] && !moved(&els, one) { return Ok(one.clone()); }
            if t.elapsed() > Duration::from_secs(1) { return Err(LOST.into()); }
            sleep(150);
        }
    }

    fn droid_find(&mut self, p: &Pick, spec: &str) -> R<Item> {
        self.droid_return()?;
        let skip = std::mem::take(&mut self.skip);
        let limit = self.patience.unwrap_or(Duration::from_secs(8));
        self.droid_settled(limit, &skip, |els| one(p, els)).map_err(|e| if e == replay::HERE { e } else { format!("{spec} {e}") })
    }

    /// 고른 것이 나타나 제자리에 멎을 때까지. 화면의 다른 곳은 움직여도 된다.
    fn droid_settled(&mut self, limit: Duration, skip: &[Pick], pick: impl Fn(&[(u32, Item)]) -> Result<usize, String>) -> R<Item> {
        let (t, mut was) = (Instant::now(), None);
        let mut read = self.droid_now();
        loop {
            halted()?;
            // 움직이거나 읽지 못한 것은 곧 달라질 수 있어 적어도 1초는 다시 본다
            let mut over = t.elapsed() > limit.max(Duration::from_secs(1));
            let why = match read {
                Err(e) if crate::droid::paused(&e) => return Err(e),
                Err(e) => e,
                Ok(els) if skip.iter().any(|p| any(p, &els)) => return Err(replay::HERE.into()),
                Ok(els) => match pick(&els) {
                    Err(e) => { was = None; over = t.elapsed() > limit && self.mob.ready.sure(); e }
                    Ok(i) => {
                        let (n, e) = els[i].clone();
                        let stays = was.as_ref().is_some_and(|w: &Item| w.node == e.node && if e.photo { near(w, &e, 8) } else { w.at == e.at });
                        // 승인을 받아야 하는 것이면 금액과 받는 사람까지 다시 읽는다
                        let light = e.photo && e.names.iter().all(|n| self.pol.gate_read(n) == Gate::Free);
                        if stays || light && (self.mob.ready.steady(&e) || self.droid_calm(&e)?) {
                            if self.me.mob.seen.is_empty() { self.droid_keep(&els); }
                            self.mob.els.insert(n, e.clone());
                            return Ok(e);
                        }
                        was = Some(e);
                        "자리가 계속 움직임".into()
                    }
                },
            };
            if over { return Err(why); }
            sleep(if was.is_some() { 80 } else { 200 });
            read = self.droid_read(false);
        }
    }

    /// 다시 찍어 그 자리가 그대로인지만 본다. 글자를 다시 읽지 않아 빠르다.
    fn droid_calm(&mut self, e: &Item) -> R<bool> {
        let now = self.droid_snap()?;
        Ok(self.mob.pic.as_ref().is_some_and(|(p, k)| p.calm(&now.0, e.at.map(|v| (v as f64 * k) as i32))))
    }

    /// 번호나 줄이 가리키는 폰의 요소.
    fn droid_on(&mut self, r: &str) -> R<Item> {
        match Pick::parse(r) {
            Some(p) if p.is_element() => self.droid_find(&p, r),
            Some(_) => Err(format!("폰의 요소가 아님: {r}")),
            None => {
                let n: u32 = r.strip_prefix('p').and_then(|n| n.parse().ok()).ok_or_else(|| format!("폰의 요소 번호가 아님: {r}. 폰은 p12처럼 p로 시작함"))?;
                let e = self.mob.els.get(&n).cloned().ok_or_else(|| format!("{r}를 모름. look을 다시 하세요"))?;
                self.droid_fresh(&e)
            }
        }
    }

    /// 지금 보이는지만 본다.
    pub(super) fn droid_there(&mut self, p: &Pick) -> R<bool> {
        if self.lane == Lane::Pc {
            // PC에서 할 단계의 조건이 폰의 앱일 때
            let v = self.droid("state", json!({}))?;
            return Ok(p.any(&[Seen { kind: "phone", name: v["app"].as_str().unwrap_or(""), value: v["pkg"].as_str().unwrap_or(""), line: "" }]));
        }
        // 방금 읽은 것이라도 그사이 앱이 바뀌었을 수 있다
        self.droid_read(false)?;
        if p.is_phone() { return self.droid_sees(|s, _| p.any(&[Seen { kind: "phone", name: &s.app, value: &s.pkg, line: "" }])); }
        if !p.is_element() { return Err("폰에서 할 단계의 unless에는 폰의 요소나 phone \"앱\"을 적으세요".into()); }
        self.droid_sees(|_, els| any(p, els))
    }

    /// 이 가운데 하나라도 보이는지.
    pub(super) fn droid_any(&mut self, all: &[Pick]) -> R<bool> { self.droid_sees(|_, els| all.iter().any(|p| any(p, els))) }

    /// 누르고 들어갔던 곳에서 한 걸음 돌아온다.
    pub(super) fn droid_back(&mut self, home: &str) -> R<()> {
        let mut at = self.droid_app()?;
        // 우리가 누른 것으로는 홈 화면에 가지 않는다
        if at != home && at.contains("launcher") { return Err("사용자가 폰에서 다른 화면으로 나가 멈춤".into()); }
        // 다른 앱으로 넘어갔어도 「뒤로」로 나온다. 브라우저는 그때 이번에 열린 탭을 닫는다
        let t = Instant::now();
        for _ in 0..if at == home { 1 } else { BACKS } {
            if t.elapsed() > LEAVING { break; }
            self.droid_key("back")?;
            if at == home { break; }
            at = self.droid_left(&at)?;
            if at == home || at.contains("launcher") { break; }
        }
        let back = at == home;
        if !back { self.droid("open", json!({ "what": home }))?; }
        self.record(if back { "key" } else { "open" }, &Ok("돌아옴".into()));
        Ok(())
    }

    /// `each`에 맞는 것 가운데 아직 안 누른 맨 위의 것을 누른다. 안 보이면 아래로 밀며 찾고, 끝까지 없으면 None.
    pub(super) fn droid_next(&mut self, s: &Step, spec: &str, home: &str, done: &mut Vec<Done>) -> R<Option<String>> {
        let pick = |l: &str| replay::element(l).ok_or_else(|| format!("look에 보이는 줄을 적으세요: {l}"));
        let picks = |l: &Option<Lines>| l.iter().flat_map(|l| l.all()).map(|l| pick(l)).collect::<R<Vec<Pick>>>();
        let (on, not_on) = (picks(&s.on)?, picks(&s.not_on)?);
        let row = Row { want: pick(spec)?, only: picks(&s.beside)?, not: picks(&s.except)?, below: picks(&s.below)?, within: s.within.unwrap_or(100) };
        // 방금 하고 온 것이 끝났는지는 돌아온 그 자리에서만 안다
        let over = std::cell::Cell::new(false);
        // 더 밀리지 않은 때
        let mut last: Option<Instant> = None;
        let back = (!done.is_empty()).then(Instant::now);
        for n in 0..SCREENS {
            let tall = self.me.mob.now.tall;
            let choose = |els: &[(u32, Item)]| -> Result<usize, String> {
                if !on.iter().any(|p| any(p, els)) || not_on.iter().any(|p| any(p, els)) { return Err(AWAY.into()); }
                if n == 0 && done.last().is_some_and(|d| is_over(els, &row.want, d, tall)) { over.set(true); }
                let skip: Vec<&[String]> = done.iter().enumerate().filter(|(i, d)| !d.over && !(over.get() && i + 1 == done.len())).map(|(_, d)| &d.names[..]).collect();
                next_of(els, &row, &skip, tall).ok_or_else(|| "없음".to_string())
            };
            let rest = |all: Duration, t: Instant| all.saturating_sub(t.elapsed());
            let limit = last.map_or(Duration::ZERO, |t| rest(FILLING, t).max(back.map_or(Duration::ZERO, |t| rest(PASSING, t))));
            let found = self.droid_settled(limit, &[], choose);
            if n == 0 && let Some(d) = done.last_mut() { d.over |= over.get(); }
            match found {
                Ok(e) => {
                    let (name, y) = (beside(&self.me.mob.now.items, &e), e.center().1);
                    let r = self.droid_do(&Step { click: Some(Target::Ref(spec.into())), ..Step::default() }, On::El(Box::new(e)));
                    if let Err(e) = r { return Err(match self.wanted.take() { Some(c) => format!("승인이 필요한 \"{}\" 앞에서 멈춤. repeat 밖에서 따로 하세요", c.what), None => e }); }
                    done.push(Done { names: name.clone(), y, over: false });
                    return Ok(Some(name.join(" ")));
                }
                Err(e) if e == "없음" => {}
                Err(e) if e == AWAY && n > 0 => {
                    // 밀어 내려오다 목록을 지나쳤다. 앞서 누른 것이 늦게 열려 덮은 것이면 돌아와 마저 본다
                    if self.droid_app()? == home { return Ok(None); }
                    self.droid_back(home)?;
                    last = None;
                    continue;
                }
                Err(e) => return Err(e),
            }
            if last.is_some() { return Ok(None); }
            let t = Instant::now();
            last = (self.droid_scroll(&On::Screen, true, 1, false)? == 0).then_some(t);
        }
        Ok(None)
    }

    pub(super) fn droid_line_of(&mut self, n: u32) -> Option<String> {
        self.mob.els.get(&n)?;
        let at = self.me.mob.seen.iter().position(|(k, _)| *k == n)?;
        Some(Pick::of(&seen(&self.me.mob.seen), at))
    }

    // ---- 하기 ----

    pub(super) fn droid_step(&mut self, s: &Step) -> R<String> {
        // 어느 화면에서나 같은 것은 그냥 한다
        let same = s.open.is_some() || s.focus.is_some() || s.wait_for.is_some() || s.key.as_deref().is_some_and(|k| matches!(k.to_lowercase().as_str(), "home" | "홈" | "recents" | "최근" | "notifications" | "알림"));
        if !same { self.droid_same()?; }
        if s.sum.is_some() { return self.droid_add(s); }
        if s.dial { return self.droid_dial(); }
        let on = match [&s.click, &s.double, &s.right, &s.hover, &s.drag, &s.scroll].into_iter().flatten().next() {
            Some(Target::At([x, y])) => {
                let k = self.me.mob.scale;
                if k <= 0.0 { return Err("좌표를 쓰기 전에 shot을 먼저 하세요".into()); }
                On::At((*x as f64 / k) as i32, (*y as f64 / k) as i32)
            }
            Some(Target::Ref(r)) if is_phone(r) => On::Screen,
            Some(Target::Ref(r)) => {
                let e = self.droid_on(r)?;
                match s.off { Some(p) => { let (x, y) = self.droid_away(e.center(), p); On::At(x, y) } None => On::El(Box::new(e)) }
            }
            None => match s.set.as_ref().or(s.into.as_ref()) { Some(r) => On::El(Box::new(self.droid_on(r)?)), None => On::Screen },
        };
        self.droid_do(s, on)
    }

    /// 화면 크기의 [가로 %, 세로 %]만큼 떨어진 자리.
    fn droid_away(&self, (x, y): (i32, i32), [r, d]: [i32; 2]) -> (i32, i32) { (x + self.me.mob.now.wide * r / 100, y + self.me.mob.now.tall * d / 100) }

    /// 그것을 누르기 전에. 끌기도 제자리에서 하면 누르는 것이고, 길게 눌러 결제하는 단추도 있다.
    fn droid_gate(&mut self, e: &Item) -> R<()> {
        let pad = || is_pin_pad(&self.me.mob.now.items.iter().map(|e| (0, e.clone())).collect::<Vec<_>>());
        if e.name.len() == 1 && e.name.as_bytes()[0].is_ascii_digit() && pad() { return Err("비밀번호 숫자판은 사용자가 직접 눌러야 함".into()); }
        let names = if e.names.is_empty() { vec![e.name.clone()] } else { e.names.clone() };
        let Some(name) = strictest(&names, |n| if self.me.mob.now.photo { self.pol.gate_read(n) } else { self.pol.gate_within(n, 60, To::Here) })? else { return Ok(()) };
        let lines: Vec<String> = self.me.mob.now.items.iter().filter(|e| !e.secret)
            .filter_map(|e| if e.photo { Some(squeeze(&mended(e), 120)).filter(|l| !l.is_empty() && (e.kind != "button" || is_money(l))) } else { consent::told(e.kind == "button", &e.name, &e.value) }).collect();
        let s = &self.me.mob.now;
        let place = if s.title.is_empty() || s.title == s.app { format!("폰 · {}", s.app) } else { format!("폰 · {} · {}", s.app, squeeze(&s.title, 60)) };
        let (what, place) = if s.photo { (self.pol.mend(name), format!("{place} (사진에서 읽음)")) } else { (name.clone(), place) };
        self.consent(Consent { what, place, facts: facts(&lines) })
    }

    pub(super) fn touch(&mut self, path: &[(i32, i32)], ms: u64, times: u32, hold: u64) -> R<()> {
        let path: Vec<[i32; 2]> = path.iter().map(|(x, y)| [*x, *y]).collect();
        self.droid("touch", json!({ "path": path, "ms": ms, "times": times, "hold": hold })).map(|_| ())
    }

    /// 몇 화면 밀렸는지. 밀었다고 답하고 그대로인 앱이 있어 정말 움직였는지 보고, 안 되면 손가락으로 민다.
    /// 틀이 여러 겹이면 내려갈 때는 바깥부터(제목이 먼저 접힌다), 올라갈 때는 안쪽부터.
    fn droid_scroll(&mut self, on: &On, down: bool, pages: u32, finger: bool) -> R<u32> {
        let order = |w: &Self| -> Vec<u64> {
            let main = &w.me.mob.now.rolls;
            let mut ids = match on { On::El(e) => e.roll.filter(|r| !main.contains(r)).map_or_else(|| if e.roll.is_some() { main.clone() } else { vec![] }, |r| vec![r]), _ => main.clone() };
            if !down { ids.reverse(); }
            ids
        };
        let push = |w: &mut Self, id: Option<u64>, finger: bool| w.droid("scroll", json!({ "node": id, "down": down, "pages": 1, "finger": finger }));
        let mut ids = order(self);
        let (mut at, mut lied, mut again) = (if finger { ids.len() } else { 0 }, finger || ids.is_empty(), true);
        // 같은 화면에서 같은 쪽으로 또 밀면 앞에서 움직였던 것부터. 안 움직이던 것을 다시 밀어 보지 않는다
        if let Some((was, way, id)) = &self.mob.rolled && !finger && *way == down {
            match id {
                // 광고 줄처럼 끼어드는 것이 있어 목록 전부가 같은지는 보지 않는다
                Some(id) => at = ids.iter().position(|x| x == id).unwrap_or(0),
                None if *was == ids => (at, lied) = (ids.len(), true),
                None => {}
            }
        }
        for went in 0..pages {
            halted()?;
            loop {
                let was = self.me.mob.now.items.clone();
                let by = at >= ids.len();
                // 맨 위에서 손가락으로 더 당기면 새로고침이 된다. 모두 더 못 간다고 했으면 거기까지
                if by && !down && !lied { return Ok(went); }
                let v = match push(self, if by { ids.last().copied() } else { Some(ids[at]) }, by) {
                    // 그사이 목록이 새로 만들어졌다
                    Err(e) if again && e.contains("사라짐") && matches!(on, On::Screen) => { again = false; self.droid_ready()?; ids = order(self); at = 0; continue }
                    r => r?,
                };
                // 더 못 간다고 한 것이 아니면, 늦게 움직이는 것일 수 있다
                let gone = |s: &Screen, _: &Els| moved(&was, &s.items, &ids, down);
                let went_on = if v.as_u64() == Some(0) { let els = self.droid_read(false)?; gone(&self.me.mob.now, &els) } else { self.droid_sees(gone)? };
                if went_on { self.mob.rolled = Some((ids.clone(), down, ids.get(at).copied())); break; }
                if by { self.mob.rolled = None; return Ok(went); }
                lied |= v.as_u64() != Some(0);
                at += 1;
            }
        }
        Ok(pages)
    }

    fn droid_do(&mut self, s: &Step, on: On) -> R<String> {
        // 사진의 좌표는 그 자리의 요소로 이름을 알아내 같은 승인을 받는다
        let (el, spot) = match &on {
            On::El(e) => (Some((**e).clone()), e.center()),
            On::At(x, y) => {
                self.droid_return()?;
                let els = self.droid_read(false)?;
                let under = els.iter().map(|(_, e)| e).filter(|e| *x >= e.at[0] && *x < e.at[2] && *y >= e.at[1] && *y < e.at[3])
                    .min_by_key(|e| (e.at[2] - e.at[0]) as i64 * (e.at[3] - e.at[1]) as i64).cloned();
                (under, (*x, *y))
            }
            On::Screen => (None, (0, 0)),
        };
        let press = s.click.is_some() || s.double.is_some() || s.right.is_some();
        let press = press || s.drag.is_some();
        let el = if self.me.mob.now.photo && press && !matches!(on, On::Screen) { Some(self.droid_under(el, spot)?) } else { el };
        if s.drag.is_some() && let Some(e) = &el { self.droid_gate(e)?; }
        if matches!(on, On::At(..)) && press && let Some(why) = &self.me.mob.now.blind { return Err(format!("무엇을 누르는지 볼 수 없음. {why}")); }
        let known = match &s.r#as { Some(n) => Some(self.droid_name(n, spot)?), None => None };
        if s.hover.is_some() && let Some(k) = known { return Ok(k); }
        let need = |what: &str| el.clone().ok_or_else(|| format!("{what}에는 요소 번호가 필요함"));
        let at = matches!(on, On::At(..));

        for (t, right, times) in [(&s.click, false, 1), (&s.double, false, 2), (&s.right, true, 1)] {
            if t.is_none() { continue; }
            if matches!(on, On::Screen) { return Err("누를 요소 번호를 적으세요".into()); }
            let name = el.as_ref().map(|e| e.name.clone()).unwrap_or_default();
            if let Some(e) = &el { self.droid_gate(e)?; }
            let short = squeeze(&name, 60);
            let node = el.as_ref().and_then(|e| if right { e.long } else { e.act });
            if let (Some(id), false, false, 1) = (node, s.mouse, at, times) {
                self.droid("act", json!({ "node": id, "do": if right { "long" } else { "click" } }))?;
                return Ok(format!("\"{short}\" {}", if right { "길게 누름" } else { "누름" }));
            }
            self.touch(&[spot], if right { HOLD } else { TAP }, times, 0)?;
            if short.is_empty() && self.me.mob.now.photo { return Ok("글자가 없는 자리를 손가락으로 누름. 무엇인지 알았으면 as로 이름을 붙이면 다음에 보임".into()); }
            return Ok(format!("\"{short}\" 손가락으로 {}", if right { "길게 누름" } else { "누름" }));
        }
        if s.hover.is_some() { return Err("폰에는 올려 두기가 없음".into()); }
        if s.drag.is_some() {
            let to = match &s.to {
                None if s.by.is_some() => self.droid_away(spot, s.by.unwrap_or_default()),
                Some(Target::At([x, y])) if self.me.mob.scale > 0.0 => ((*x as f64 / self.me.mob.scale) as i32, (*y as f64 / self.me.mob.scale) as i32),
                Some(Target::Ref(r)) => self.droid_on(r)?.center(),
                _ => return Err("drag에는 to나 by가 필요함".into()),
            };
            self.touch(&[spot, to], 400, 1, if s.mouse { HOLD } else { 0 })?;
            return Ok("끌어 놓음".into());
        }
        if s.scroll.is_some() {
            // PC의 세 칸이 폰의 한 화면쯤이다
            let n = s.amount.unwrap_or(3).clamp(-60, 60);
            let pages = n.unsigned_abs().div_ceil(3).max(1);
            // 막 연 앱은 가라앉은 다음에
            if matches!(on, On::Screen) { if self.me.mob.seen.is_empty() { self.droid_ready()?; } else { self.droid_read(false)?; } }
            let went = self.droid_scroll(&on, n >= 0, pages, s.mouse)?;
            return Ok(if went < pages { format!("{went}화면. 끝까지 옴") } else { format!("{went}화면") });
        }
        if s.set.is_some() || s.r#type.is_some() && el.is_some() {
            let e = need("넣기")?;
            let text = s.text.as_deref().or(s.r#type.as_deref()).ok_or("set에는 text가 필요함")?;
            if e.secret { return Err(OWN.into()); }
            if e.kind != "edit" && s.set.is_some() { return Err("글을 넣는 칸이 아님. 눌러서 고르세요".into()); }
            let v = self.droid("write", json!({ "node": e.node, "text": text, "add": s.set.is_none() }))?;
            let now = v.as_str().unwrap_or("");
            check_typed(text, now)?;
            return Ok(format!("\"{}\"에 {}자 넣음", squeeze(&e.name, 40), text.chars().count()));
        }
        if let Some(text) = &s.r#type {
            self.droid_focus()?;
            self.droid("type", json!({ "text": text }))?;
            return Ok(format!("{}자 입력", text.chars().count()));
        }
        if let Some(combo) = &s.key {
            let c = combo.to_lowercase().replace(' ', "");
            let key = match c.as_str() {
                "back" | "esc" | "escape" | "alt+left" | "뒤로" => "back", "home" | "홈" => "home", "recents" | "최근" => "recents",
                "notifications" | "알림" => "notifications", "enter" | "return" => "enter", "backspace" => "backspace", "tab" => "tab",
                "up" => "up", "down" => "down", "left" => "left", "right" => "right",
                _ => return Err(format!("폰에 없는 키: {combo}. back home recents notifications enter backspace tab 화살표")),
            };
            if !matches!(key, "back" | "home" | "recents" | "notifications") {
                self.droid_return()?;
                self.droid_focus()?;
                // 초점이 단추에 있으면 Enter가 그것을 누른다
                if key == "enter" && let Some(e) = self.me.mob.now.items.iter().find(|e| e.kind != "edit" && e.focused).cloned() { self.droid_gate(&e)?; }
            }
            self.droid("key", json!({ "key": key }))?;
            // 우리가 넘긴 화면이다. 이어서 하는 단계를 사용자가 넘긴 것으로 보지 않는다
            if matches!(key, "home" | "recents" | "notifications") { self.me.mob.sure = true; }
            return Ok(key.into());
        }
        if let Some(what) = &s.open {
            if super::tidy::ours(what) { return Err("승인 앱과 「폰 조작」 앱은 열지도 누르지도 않음 (Claude가 스스로 승인하지 못하게). 새 버전은 pc app으로 받게 함".into()); }
            let v = self.droid("open", json!({ "what": what }))?;
            (self.me.mob.now, self.me.mob.seen) = (Screen::default(), vec![]);
            return Ok(format!("phone \"{}\" {}", v["app"].as_str().unwrap_or(""), v["pkg"].as_str().unwrap_or("")));
        }
        if s.focus.is_some() { return self.droid("wake", json!({})).map(|_| "폰 화면을 켬".into()); }
        if let Some(what) = &s.close {
            if s.new { return self.tidy_end(false); }
            if is_phone(what) { return Err("닫을 앱의 이름을 적으세요. 이번에 새로 뜬 것을 모두 닫으려면 \"new\":true. 그냥 나가려면 key home".into()); }
            return self.shut_app(what);
        }
        if let Some(q) = &s.wait_for {
            let (t, wants) = (Instant::now(), replay::wants(q));
            let limit = Duration::from_millis(s.wait.unwrap_or(8000).min(60_000));
            loop {
                halted()?;
                match self.droid_read(false) {
                    Ok(els) if wants.iter().any(|(pick, low)| match pick { Some(p) => any(p, &els), None => els.iter().any(|(_, e)| says(e, low)) }) => return Ok(format!("{}ms 만에 나타남", t.elapsed().as_millis())),
                    Err(e) if crate::droid::paused(&e) => return Err(e),
                    _ => {}
                }
                if t.elapsed() > limit { return Err(replay::LATE.into()); }
                sleep(300);
            }
        }
        Err("할 일이 없는 단계".into())
    }

    /// 글자가 들어갈 칸이 비밀번호 칸이면 멈춘다.
    fn droid_focus(&mut self) -> R<()> {
        let els = self.droid_read(false)?;
        if els.iter().any(|(_, e)| e.secret && e.focused) { return Err(OWN.into()); }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::photo::pad;
    use super::*;

    fn lines(nodes: Value) -> Vec<String> {
        elements(&json!({ "w": 1000, "h": 2000, "nodes": nodes })).into_iter().map(|e| e.line).collect()
    }

    fn drawn(name: &str) -> Vec<Item> {
        let p = Pic::open(&std::fs::read(format!("{}/../tools/pics/{name}.jpg", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
        pictured(&p, 1.0, &Names::default()).unwrap()
    }

    #[test]
    fn a_pin_pad_in_a_picture() {
        let b = pad(&drawn("pin")).unwrap();
        assert!(b[1] < 1560 && b[1] > 400 && b[3] > 2190, "{b:?}");
        for n in ["home", "send", "all"] { assert_eq!(pad(&drawn(n)), None, "{n}"); }
    }

    #[test]
    fn a_picture_is_searched_by_the_right_word() {
        let v: Vec<(u32, Item)> = drawn("home").into_iter().enumerate().map(|(i, e)| (i as u32, e)).collect();
        let i = one(&Pick::parse("text \"이체하기\"").unwrap(), &v).unwrap();
        assert!(v[i].1.at[0] > 600 && v[i].1.at[1] > 690, "{:?}", v[i]);
        assert!(!any(&Pick::parse("text \"송금하기\"").unwrap(), &v));
        assert!(v.iter().any(|(_, e)| says(e, "512,340")) && v.iter().any(|(_, e)| e.line.starts_with("image [이름 없음: 가로 90% 세로 5%]")), "{v:#?}");
    }

    #[test]
    fn amounts_read_two_ways_are_told() {
        let e = |v: &[&str]| Item { photo: true, name: v[0].into(), names: v.iter().map(|t| t.to_string()).collect(), ..Item::default() };
        assert_eq!(mended(&e(&["50,000원", "50 000원"])), "50,000원");
        assert_eq!(mended(&e(&["50,000원", "58,000원"])), "50,000원 (다르게도 읽힘: 58,000원)");
        assert_eq!(mended(&e(&["이제금액"])), "이체금액");
    }

    #[test]
    fn people_are_not_mixed_up() {
        assert!(!same_word("김민주", "김민수") && same_word("김 민수", "김민수") && same_word("아니오", "아니요") && same_word("이세하기", "이체하기"));
        assert!(!same_word("받기", "닫기") && !same_word("선물 보기", "선물 받기") && same_word("달기", "닫기") && same_word("닫기", "닫기"));
        let e = |name: &str, y: i32| Item { photo: true, kind: "text", name: name.into(), names: vec![name.into()], at: [0, y, 100, y + 40], ..Item::default() };
        let els = |v: &[(&str, i32)]| v.iter().enumerate().map(|(i, (n, y))| (i as u32, e(n, *y))).collect::<Vec<_>>();
        let was = e("김민수", 100);
        assert!(again(&was, &els(&[("김민주", 100)]), 20).is_none());
        // 똑같은 것이 있으면 비슷한 것보다 먼저
        assert_eq!(again(&was, &els(&[("김민주", 100), ("김민수", 400)]), 20).unwrap().at[1], 400);
        assert!(again(&e("이체하기", 100), &els(&[("이세하기", 104)]), 20).is_some() && again(&e("이체하기", 100), &els(&[("이세하기", 400)]), 20).is_none());
    }

    #[test]
    fn a_button_on_another_row() {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(other_row(&v(&["우유", "2,900원", "담기"]), &v(&["식빵", "2,900원", "담기"]), "담기"));
        assert!(!other_row(&v(&["우유", "1", "담기"]), &v(&["우유", "2", "담기"]), "담기"));
        assert!(!other_row(&v(&["2,900원", "담기"]), &v(&["3,900원", "담기"]), "담기"));
    }

    #[test]
    fn a_row_swallows_its_words() {
        let v = json!([
            { "i": 1, "c": "FrameLayout", "b": [0, 0, 1000, 2000], "f": "c" },
            { "i": 2, "p": 0, "c": "RecyclerView", "b": [0, 100, 1000, 1900], "f": "S" },
            { "i": 3, "p": 1, "c": "LinearLayout", "b": [0, 100, 1000, 300], "f": "cli" },
            { "i": 4, "p": 2, "c": "TextView", "t": "홍길동", "b": [0, 100, 500, 200], "f": "" },
            { "i": 5, "p": 2, "c": "TextView", "t": "내일  봐요", "b": [0, 200, 500, 300], "f": "" },
            { "i": 6, "p": 1, "c": "TextView", "t": "안내", "b": [0, 300, 500, 400], "f": "" },
            { "i": 7, "p": 0, "c": "ImageButton", "v": "send", "b": [900, 1900, 1000, 2000], "f": "cD" },
        ]);
        let e = elements(&json!({ "w": 1000, "h": 2000, "nodes": v }));
        assert_eq!(e.iter().map(|e| e.line.as_str()).collect::<Vec<_>>(), ["item \"홍길동, 내일 봐요\"", "text \"안내\"", "button [이름 없음: send] [비활성]"]);
        // 바탕이 눌리는 화면이라도 글은 그 자리를 손가락으로 누른다
        assert_eq!((e[0].act, e[0].roll, e[1].act), (Some(3), Some(2), None));
    }

    #[test]
    fn switches_and_fields() {
        let v = json!([
            { "i": 1, "c": "LinearLayout", "b": [0, 0, 1000, 100], "f": "c" },
            { "i": 2, "p": 0, "c": "TextView", "t": "알림", "b": [0, 0, 500, 100], "f": "" },
            { "i": 3, "p": 0, "c": "Switch", "b": [800, 0, 1000, 100], "f": "kK" },
            { "i": 4, "c": "EditText", "t": "검색어 입력", "b": [0, 100, 1000, 200], "f": "cET" },
            { "i": 5, "c": "EditText", "h": "메모", "t": "우유", "b": [0, 200, 1000, 300], "f": "cEf" },
            { "i": 6, "c": "EditText", "h": "카드 번호", "t": "1234", "b": [0, 300, 1000, 400], "f": "cE" },
            { "i": 7, "c": "EditText", "t": "••••", "b": [0, 400, 1000, 500], "f": "cEP" },
            { "i": 8, "c": "SeekBar", "t": "12792", "d": "소리", "g": "40%", "b": [0, 500, 1000, 600], "f": "R" },
        ]);
        assert_eq!(lines(v), ["check \"알림\" [켜짐]", "edit \"검색어 입력\"", "edit \"메모\" = \"우유\" [포커스]", "edit \"카드 번호\" [비밀번호]", "edit [비밀번호]", "slider \"소리\" = \"40%\""]);
    }

    #[test]
    fn secrets_and_pin_pads() {
        let pad = |title: &str| -> Vec<(u32, Item)> { (0..10).map(|n| n.to_string()).chain([title.to_string()]).map(|name| (0, Item { name, ..Item::default() })).collect() };
        assert!(is_pin_pad(&pad("간편 비밀번호를 입력하세요")) && !is_pin_pad(&pad("보낼 금액")));
    }

    #[test]
    fn a_row_is_a_button_or_an_item() {
        let el = |kind: &'static str, name: &str| (0, Item { kind, name: name.into(), line: format!("{kind} \"{name}\""), ..Item::default() });
        let p = |s: &str| Pick::parse(s).unwrap();
        let els = [el("item", "연결"), el("button", "검색"), el("text", "검색")];
        assert_eq!((one(&p("button \"연결\""), &els), one(&p("item \"검색\""), &els), one(&p("text \"검색\""), &els)), (Ok(0), Ok(1), Ok(2)));
        assert!(any(&p("button \"연결\""), &els) && !any(&p("edit \"연결\""), &els));
        // 말한 종류가 있으면 그것만 본다
        assert_eq!(one(&p("button \"검색\""), &[el("item", "검색"), el("button", "검색")]), Ok(1));
        assert!(one(&p("item \"검색\""), &[el("button", "검색"), el("button", "검색")]).is_err());
    }

    #[test]
    fn frames_to_scroll_from_the_outside() {
        let n = |i: u64, p: Option<u64>, h: i64, f: &str| json!({ "i": i, "p": p, "b": [0, 0, 100, h], "f": f });
        assert_eq!(rolls(&json!({ "nodes": [n(9, None, 50, "S"), n(1, None, 200, "S"), n(2, Some(1), 200, ""), n(3, Some(2), 180, "S"), n(4, Some(3), 60, "S")] })), [1, 3]);
        assert!(rolls(&json!({ "nodes": [n(1, None, 200, "c")] })).is_empty());
    }

    #[test]
    fn walks_a_list_one_by_one() {
        let shown = |name: &str| -> Vec<(u32, Item)> { drawn(name).into_iter().enumerate().map(|(i, e)| (i as u32, e)).collect() };
        let p = |s: &str| vec![Pick::parse(s).unwrap()];
        let (a, b) = (shown("cart"), shown("cart2"));
        let want = p("text \"*원\"");
        let row = |only: &[Pick], not: &[Pick], below: &[Pick], within| Row { want: want[0].clone(), only: only.to_vec(), not: not.to_vec(), below: below.to_vec(), within };
        let next = |els: &[(u32, Item)], only: &[Pick], not: &[Pick], done: &[&[String]], tall| next_of(els, &row(only, not, &[], 100), done, tall).map(|i| els[i].1.name.clone());
        let (visit, game) = (p("text \"값이 내렸어요\""), p("text \"단추 세트\""));
        assert_eq!(next(&a, &[], &[], &[], 2316).as_deref(), Some("700원"));
        assert_eq!(next(&a, &visit, &[], &[], 2316).as_deref(), Some("100원"));
        assert_eq!(next(&a, &visit, &game, &[], 2316).as_deref(), Some("200원"));
        // 화면이 거기서 잘렸으면 아직 누르지 않는다
        assert_eq!(next(&a, &visit, &game, &[], 1930), None);
        let names = ["값이 내렸어요".to_string(), "반값 사과 상자".into(), "200원".into()];
        let done = [&names[..]];
        assert_eq!(next(&a, &visit, &game, &done, 2316), None);
        assert_eq!(next(&b, &visit, &game, &done, 2316).as_deref(), Some("300원"));
        // 정한 줄 아래, 정한 만큼 안에 있는 것만
        let under = |within| next_of(&a, &row(&visit, &[], &game, within), &[], 2316).map(|i| a[i].1.name.clone());
        assert_eq!((under(10), under(40).as_deref()), (None, Some("200원")));
        assert_eq!(next_of(&b, &row(&visit, &[], &game, 100), &[], 2316), None);
        // 돌아온 자리에 단추가 그대로면 아직이고, 단추만 없어졌으면 끝난 것이다. 자리가 다르면 모른다
        let y = a.iter().find(|(_, e)| e.name == "200원").unwrap().1.center().1;
        let d = |y| Done { names: names.to_vec(), y, over: false };
        let gone: Vec<(u32, Item)> = a.iter().filter(|(_, e)| e.name != "200원").cloned().collect();
        assert!(!is_over(&a, &want[0], &d(y), 2316) && is_over(&gone, &want[0], &d(y), 2316) && !is_over(&gone, &want[0], &d(y - 600), 2316) && !is_over(&b, &want[0], &d(y), 2316));
        let of = |v: &[(u32, Item)]| v.iter().map(|(_, e)| e.clone()).collect::<Vec<_>>();
        assert!(moved(&of(&a), &of(&b), &[1], true) && !moved(&of(&b), &of(&b), &[1], true) && !moved(&of(&a), &of(&a), &[1], false));
    }

    #[test]
    fn knows_when_a_list_moved() {
        let el = |line: &str, y: i32, roll: Option<u64>| Item { line: line.into(), at: [0, y, 100, y + 50], roll, ..Item::default() };
        let page = |names: &[&str], from: i32, clock: &str| -> Vec<Item> {
            let list = names.iter().enumerate().map(|(i, n)| el(n, from + i as i32 * 50, Some(1)));
            [el(clock, 0, None)].into_iter().chain(list).collect()
        };
        let was = page(&["가", "나", "다"], 100, "12:40");
        assert!(!moved(&was, &page(&["가", "나", "다"], 100, "12:41"), &[1], true));
        assert!(!moved(&was, &page(&["가", "나 (새 글)", "다"], 100, "12:40"), &[1], true));
        assert!(moved(&was, &page(&["나", "다", "라"], 100, "12:40"), &[1], true));
        assert!(!moved(&was, &page(&["나", "다", "라"], 100, "12:40"), &[1], false));
        assert!(!moved(&was, &page(&["가", "나"], 160, "12:40"), &[1], true) && moved(&was, &page(&["가", "나"], 160, "12:40"), &[1], false));
        assert!(moved(&was, &page(&["라", "마", "바"], 100, "12:40"), &[1], true));
        assert!(!moved(&[], &[], &[1], true));
        // 상품마다 붙는 짧은 글이 자리를 바꿔 보여도 상품이 움직인 쪽을 믿는다
        let shop = |v: &[(&str, i32)]| -> Vec<Item> { v.iter().map(|(n, y)| Item { name: (*n).into(), ..el(n, *y, Some(1)) }).collect() };
        let a = shop(&[("순한 비누 100g 4개, 5,900원", 900), ("광고", 1000), ("새 상품", 1100), ("올리브 비누 90g 8개, 9,900원", 2011)]);
        let b = shop(&[("올리브 비누 90g 8개, 9,900원", 713), ("광고", 1200), ("새 상품", 1300), ("쌀 비누 120g 3개, 7,900원", 1677)]);
        let c = shop(&[("올리브 비누 90g 8개, 9,900원", 713), ("광고", 1200), ("광고", 1800), ("쌀 비누 120g 3개, 7,900원", 1677)]);
        assert!(moved(&a, &b, &[1], true) && moved(&a, &c, &[1], true) && !moved(&a, &b, &[1], false) && !moved(&a, &a, &[1], true));
        // 상품은 잘려서 이름이 다 달라졌고, 목록 안의 거르는 줄만 그대로다
        let chips = |v: Vec<Item>| -> Vec<Item> { v.into_iter().chain(["가격대", "4점 이상", "개당 매수", "총 수량", "엠보싱 유무", "브랜드"].iter().enumerate().map(|(i, n)| Item { name: (*n).into(), at: [i as i32 * 100, 300, i as i32 * 100 + 90, 360], ..el(n, 300, Some(2)) })).collect() };
        let d = chips(shop(&[("테리 수건 5장, 12,900원", 1091), ("광고", 1900)]));
        let e = chips(shop(&[("12,900원, 무료배송", 369), ("모모 수건 3장, 9,900원", 1360), ("광고", 2100)]));
        assert!(moved(&d, &e, &[1], true) && !moved(&d, &d, &[1], true));
    }

    #[test]
    fn a_shell_of_buttons_is_left_out() {
        let v = json!([
            { "i": 1, "c": "FrameLayout", "b": [0, 0, 1000, 200], "f": "ci" },
            { "i": 2, "p": 0, "c": "LinearLayout", "b": [0, 0, 500, 200], "f": "c" },
            { "i": 3, "p": 1, "c": "TextView", "t": "내 계정", "b": [0, 0, 500, 100], "f": "" },
        ]);
        assert_eq!(lines(v), ["button \"내 계정\""]);
    }

    #[test]
    fn shapes_in_a_game_are_left_out() {
        let of = |n: u32| (0..n).map(|i| (i, Item { kind: "image", photo: true, ..Item::default() })).collect::<Vec<_>>();
        assert_eq!((clutter(&of(20)), clutter(&of(21))), (0, 21));
        let named = (0..30).map(|i| (i, Item { kind: "image", photo: true, name: "알림".into(), ..Item::default() })).collect::<Vec<_>>();
        assert_eq!(clutter(&named), 0);
    }

    #[test]
    fn a_game_tells_nothing() {
        let of = |name: &str, tall: i32| elements(&json!({ "w": 1000, "h": 2000, "nodes": [{ "i": 1, "c": "SurfaceView", "d": name, "b": [0, 0, 1000, tall], "f": "" }] }));
        assert!(is_bare(&of("Game view", 2000), 1000, 2000));
        assert!(!is_bare(&of("Game view", 300), 1000, 2000), "작은 이름표는 글이다");
        assert!(!is_bare(&of(&"긴 글 ".repeat(20), 2000), 1000, 2000), "한 장을 채운 글은 읽을 것이다");
    }

    #[test]
    fn phone_words() {
        for s in ["phone", "폰", "phone \"카카오톡\"", "phone \"*\" = \"com.a.b\""] { assert!(is_phone(s), "{s}"); }
        for s in ["w1", "t1", "chrome \"phone\"", "phonebook"] { assert!(!is_phone(s), "{s}"); }
    }
}

//! 조작하는 폰. 폰 앱은 화면의 요소를 그대로 보내고 시킨 것만 누른다. 무엇을 보여 주고 무엇을 승인받을지는 여기서 정한다.
use super::*;
use crate::pick::Seen;
use crate::policy::To;
use serde_json::{Value, json};

const MOVED_LINES: usize = 200;
const TAP: u64 = 60;
const HOLD: u64 = 700;
const LOST: &str = "화면이 바뀌어 그 요소가 없음. look을 다시 하세요";

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Item {
    node: u64,
    /// 누르기를 받는 요소. 없으면 그 자리를 손가락으로 누른다
    act: Option<u64>,
    long: Option<u64>,
    /// 이것을 품은, 밀 수 있는 목록
    roll: Option<u64>,
    kind: &'static str,
    name: String,
    /// 보이는 글, 읽어 주는 이름, 안에 든 글. 승인은 가장 엄한 쪽을 따른다
    names: Vec<String>,
    value: String,
    secret: bool,
    line: String,
    at: [i32; 4],
}

impl Item {
    fn center(&self) -> (i32, i32) { ((self.at[0] + self.at[2]) / 2, (self.at[1] + self.at[3]) / 2) }
}

#[derive(Default)]
struct Screen { app: String, pkg: String, title: String, keyboard: bool, rolls: Vec<u64>, items: Vec<Item> }

#[derive(Default)]
pub(super) struct Mob {
    /// 지금 폰을 다루는 중. 창이나 탭을 다루기 시작하면 내린다
    pub cur: bool,
    refs: HashMap<u64, u32>,
    els: HashMap<u32, Item>,
    /// 마지막으로 보여 준 화면
    seen: Vec<(u32, Item)>,
    now: Screen,
    scale: f64,
    /// 이번에 보낸 단계들을 시작할 때 화면이 보여 준 그대로인지 봤다
    sure: bool,
}

/// 단계가 가리키는 것
enum On { El(Box<Item>), At(i32, i32), Screen }

/// 폰을 가리키는 말인지: phone, 폰, `phone "카카오톡"`
fn is_phone(spec: &str) -> bool {
    let s = spec.trim();
    s.eq_ignore_ascii_case("phone") || s == "폰" || Pick::parse(s).is_some_and(|p| p.is_phone())
}

/// 사용자가 직접 넣어야 하는 칸. 크롬 확장(page.js)의 `secret`과 같은 말이다.
fn is_secret(label: &str) -> bool {
    let t: String = label.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    ["카드번호", "주민번호", "주민등록번호", "여권번호", "외국인등록", "인증번호", "보안카드", "비밀번호", "password", "passwd"].iter().any(|w| t.contains(w))
        || label.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|w| matches!(w, "cvc" | "cvv" | "otp" | "pin"))
}

/// 비밀번호를 누르는 숫자판인지: 숫자 열 개가 다 있고, 비밀번호를 묻는 글이 함께 있다.
fn is_pin_pad(items: &[(u32, Item)]) -> bool {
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

/// 목록이 그쪽으로 밀렸는지. 그대로 있는 머리줄과 아래 단추는 치지 않고, 목록 안의 것이 자리를 옮겼거나 반 넘게 새것인지 본다.
/// 제목이 다시 펴지며 거꾸로 움직이는 앱이 있어 방향도 본다.
fn moved(was: &[Item], now: &[Item], down: bool) -> bool {
    let list = |v: &[Item]| -> Vec<(String, [i32; 4])> { v.iter().filter(|e| e.roll.is_some()).map(|e| (e.line.clone(), e.at)).collect() };
    let (was, now) = (list(was), list(now));
    let mut steps: Vec<i32> = vec![];
    for (l, at) in &now {
        let mut old = was.iter().filter(|(w, _)| w == l);
        // 화면 끝에 걸린 것은 잘려 보여서 한쪽 끝만 움직인다
        if let (Some((_, b)), None) = (old.next(), old.next()) { steps.push([at[1] - b[1], at[3] - b[3], at[0] - b[0], at[2] - b[2]].into_iter().max_by_key(|d| d.abs()).unwrap_or(0)); }
    }
    let went: Vec<bool> = steps.iter().filter(|d| d.abs() > 8).map(|d| (*d < 0) == down).collect();
    if !went.is_empty() { return went.iter().filter(|w| **w).count() * 2 > went.len(); }
    let stay = now.iter().filter(|(l, _)| was.iter().any(|(w, _)| w == l)).count();
    stay * 2 < now.len()
}

fn seen(els: &[(u32, Item)]) -> Vec<Seen<'_>> {
    els.iter().map(|(_, e)| Seen { kind: e.kind, name: &e.name, value: &e.value, line: &e.line }).collect()
}

/// 같은 줄도 화면이 뜨는 때에 따라 단추로도 항목으로도 읽힌다. 둘은 같은 것으로 친다.
fn plain(kind: &str) -> &str { if kind == "item" { "button" } else { kind } }

fn one(p: &Pick, els: &[(u32, Item)]) -> Result<usize, String> {
    let all = seen(els);
    p.one(&all).or_else(|e| p.swapped().filter(|_| !p.any(&all)).and_then(|q| q.one(&all).ok()).ok_or(e))
}

fn any(p: &Pick, els: &[(u32, Item)]) -> bool {
    let all = seen(els);
    p.any(&all) || p.swapped().is_some_and(|q| q.any(&all))
}

impl Worker {
    fn droid(&self, op: &str, args: Value) -> R<Value> { self.link_phone.call(op, args, Duration::from_secs(15)).map(|(v, _)| v) }

    pub(super) fn droid_host(&self) -> String { format!("폰 · {}", self.mob.now.pkg) }

    fn droid_head(&self) -> String {
        let s = &self.mob.now;
        let title = if s.title.is_empty() || s.title == s.app { s.app.clone() } else { format!("{} · {}", s.app, s.title) };
        format!("phone \"{}\" {}{}", squeeze(&title, 80), s.pkg, if s.keyboard { " [자판 열림]" } else { "" })
    }

    /// 목록에 넣을 한 줄. 등록한 폰이 없으면 아무것도 넣지 않는다.
    pub(super) fn droid_line(&mut self) -> Option<String> {
        if !self.link_phone.known() { return None; }
        if !self.link_phone.up() { return Some("phone [끊김]".into()); }
        Some(match self.link_phone.call("state", json!({}), Duration::from_secs(4)) {
            Ok((v, _)) => {
                let s = |k: &str| v[k].as_str().unwrap_or("");
                let state = [("locked", " [잠김]"), ("off", " [화면 꺼짐]"), ("paused", " [사용자가 멈춤]")].iter().filter(|(k, _)| v[*k] == true).map(|(_, t)| *t).collect::<String>();
                format!("phone \"{}\" {}{state}", squeeze(s("app"), 80), s("pkg"))
            }
            Err(e) => format!("phone [{e}]"),
        })
    }

    // ---- 보기 ----

    fn droid_read(&mut self, settle: bool) -> R<Vec<(u32, Item)>> {
        let v = self.droid("tree", json!({ "settle": settle }))?;
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        if v["hidden"] == true { return Err("폰에 승인 앱이나 「폰 조작」 앱이 떠 있음. 그 화면은 보지도 누르지도 않음. key home으로 나갈 수 있음".into()); }
        if self.mob.els.len() > 30_000 { self.mob.els.clear(); self.mob.refs.clear(); }
        let items = elements(&v);
        let mut out = Vec::with_capacity(items.len());
        for e in &items {
            let n = *self.mob.refs.entry(e.node).or_insert_with(|| { let n = self.next_ref; self.next_ref += 1; n });
            out.push((n, e.clone()));
        }
        self.mob.now = Screen { app: s("app"), pkg: s("pkg"), title: s("title"), keyboard: v["ime"] == true, rolls: rolls(&v), items };
        Ok(out)
    }

    fn droid_keep(&mut self, els: &[(u32, Item)]) {
        for (n, e) in els { self.mob.els.insert(*n, e.clone()); }
        self.mob.seen = els.to_vec();
        self.mob.cur = true;
    }

    fn droid_page(&self, els: &[(u32, Item)], find: Option<&str>, max: usize) -> String {
        let q = find.map(str::to_lowercase);
        let list: Vec<String> = els.iter().filter(|(_, e)| q.as_ref().is_none_or(|q| e.line.to_lowercase().contains(q))).map(|(n, e)| format!("e{n} {}", e.line)).collect();
        let mut out = vec![self.droid_head()];
        if list.is_empty() { out.push(if q.is_some() { "맞는 요소 없음" } else { "보이는 요소 없음. shot으로 확인하세요" }.into()); }
        let more = list.len().saturating_sub(max);
        out.extend(list.into_iter().take(max));
        if more > 0 { out.push(format!("… {more}개 더 있음. --find로 좁히세요")); }
        out.join("\n")
    }

    /// 폰을 가리키는 말이면 그 화면. 아니면 None.
    pub(super) fn droid_look(&mut self, spec: &str, find: Option<&str>) -> Option<R<String>> {
        if !is_phone(spec) { self.mob.cur = false; return None; }
        Some(self.droid_read(false).map(|els| { self.droid_keep(&els); self.mob.sure = false; self.droid_page(&els, find, LOOK_LINES) }))
    }

    pub(super) fn droid_shot(&mut self, spec: &str, max: u32) -> Option<R<(String, Vec<u8>)>> {
        if !is_phone(spec) { self.mob.cur = false; return None; }
        Some(self.link_phone.call("shot", json!({ "max": max.clamp(200, 2576) }), Duration::from_secs(20)).map(|(v, jpg)| {
            self.mob.scale = v["scale"].as_f64().unwrap_or(1.0);
            self.mob.cur = true;
            (format!("phone {}x{}{}", v["w"], v["h"], if v["black"] == true { " · 검게 나옴. 이 앱은 화면 찍기를 막음" } else { "" }), jpg)
        }))
    }

    pub(super) fn droid_changes(&mut self, ok: bool) -> Vec<String> {
        let (app, title) = (self.mob.now.pkg.clone(), self.mob.now.title.clone());
        let old: HashMap<u32, String> = self.mob.seen.iter().map(|(n, e)| (*n, e.line.clone())).collect();
        let els = match self.droid_read(true) { Ok(v) => v, Err(e) => return vec![e] };
        self.droid_keep(&els);
        self.mob.sure = false;
        let kept = els.iter().filter(|(n, _)| old.contains_key(n)).count();
        if old.is_empty() || app != self.mob.now.pkg || title != self.mob.now.title && kept * 2 < els.len() || kept * 4 < els.len() {
            return vec![self.droid_page(&els, None, MOVED_LINES)];
        }
        let mut lines: Vec<String> = els.iter().filter_map(|(n, e)| match old.get(n) {
            Some(o) if *o == e.line => None,
            Some(_) => Some(format!("~ e{n} {}", e.line)),
            None => Some(format!("+ e{n} {}", e.line)),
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
        if self.granted.is_none() || self.mob.now.pkg.is_empty() { return Ok(()); }
        let v = self.droid("state", json!({}))?;
        if v["pkg"] != self.mob.now.pkg.as_str() { self.droid("open", json!({ "what": self.mob.now.pkg }))?; }
        Ok(())
    }

    /// 폰은 사용자도 쓴다. 보여 준 뒤에 다른 앱으로 넘어갔으면 누르거나 치지 않는다.
    fn droid_same(&mut self) -> R<()> {
        if self.mob.sure || self.granted.is_some() { return Ok(()); }
        if !self.mob.now.pkg.is_empty() {
            let v = self.droid("state", json!({}))?;
            if v["pkg"] != self.mob.now.pkg.as_str() && v["locked"] != true { return Err(format!("보고 난 뒤 폰이 다른 앱으로 바뀜: \"{}\" → \"{}\". 사용자가 쓰는 중일 수 있음. 이어서 하려면 open부터", self.mob.now.app, v["app"].as_str().unwrap_or(""))); }
        }
        self.mob.sure = true;
        Ok(())
    }

    /// 누르기 직전에 다시 읽어 아직 그것인지 본다. 목록은 같은 칸을 다른 내용으로 돌려쓴다.
    fn droid_fresh(&mut self, e: &Item) -> R<Item> {
        self.droid_return()?;
        let t = Instant::now();
        loop {
            // 앱을 막 바꾸는 중에는 읽지 못할 수 있다
            let els = match self.droid_read(false) { Ok(v) => v, Err(x) if t.elapsed() > Duration::from_secs(2) => return Err(x), Err(_) => { sleep(200); continue } };
            if let Some((_, now)) = els.iter().find(|(_, x)| x.node == e.node && plain(x.kind) == plain(e.kind) && x.name == e.name) { return Ok(now.clone()); }
            let same: Vec<&Item> = els.iter().map(|(_, x)| x).filter(|x| plain(x.kind) == plain(e.kind) && x.line.strip_prefix(x.kind) == e.line.strip_prefix(e.kind)).collect();
            if let [one] = same[..] { return Ok(one.clone()); }
            if t.elapsed() > Duration::from_secs(1) { return Err(LOST.into()); }
            sleep(150);
        }
    }

    fn droid_find(&mut self, p: &Pick, spec: &str) -> R<Item> {
        self.droid_return()?;
        let (t, mut was, limit) = (Instant::now(), None, self.patience.unwrap_or(Duration::from_secs(8)));
        loop {
            halted()?;
            let why = match self.droid_read(false) {
                Err(e) => e,
                Ok(els) => match one(p, &els) {
                    Err(e) => { was = None; e }
                    Ok(i) => {
                        let e = els[i].1.clone();
                        if was == Some((e.node, e.at)) {
                            if self.mob.seen.is_empty() { self.droid_keep(&els); }
                            self.mob.els.insert(els[i].0, e.clone());
                            return Ok(e);
                        }
                        was = Some((e.node, e.at));
                        sleep(80);
                        continue;
                    }
                },
            };
            if t.elapsed() > limit { return Err(format!("{spec} {why}")); }
            sleep(200);
        }
    }

    /// 번호나 줄이 가리키는 폰의 요소. 폰의 것이 아니면 None.
    fn droid_on(&mut self, r: &str, here: bool) -> R<Option<Item>> {
        match Pick::parse(r) {
            Some(p) if here && p.is_element() => self.droid_find(&p, r).map(Some),
            Some(_) => Ok(None),
            None => {
                let e = r.strip_prefix('e').and_then(|n| n.parse::<u32>().ok()).and_then(|n| self.mob.els.get(&n)).cloned();
                e.map(|e| self.droid_fresh(&e)).transpose()
            }
        }
    }

    /// 지금 보이는지만 본다. 폰에서 볼 것이 아니면 None.
    pub(super) fn droid_there(&mut self, p: &Pick, within: Option<&str>) -> Option<R<bool>> {
        if p.is_phone() { return Some(self.droid_read(false).map(|_| p.any(&[Seen { kind: "phone", name: &self.mob.now.app, value: &self.mob.now.pkg, line: "" }]))); }
        if !p.is_element() || !within.map_or(self.mob.cur, is_phone) { return None; }
        Some(self.droid_read(false).map(|els| any(p, &els)))
    }

    pub(super) fn droid_line_of(&mut self, n: u32) -> Option<String> {
        self.mob.els.get(&n)?;
        let at = self.mob.seen.iter().position(|(k, _)| *k == n)?;
        Some(Pick::of(&seen(&self.mob.seen), at))
    }

    pub(super) fn is_droid(spec: &str) -> bool { is_phone(spec) }

    // ---- 하기 ----

    /// 이 단계가 폰에서 할 일이면 한다.
    pub(super) fn droid_step(&mut self, s: &Step) -> Option<R<String>> {
        if s.verbs() == ["wait"] { return None; }
        let spec = s.r#in.as_deref().or(s.focus.as_deref()).or(s.close.as_deref());
        // 어디인지 적지 않은 open은 늘 PC다
        let here = match spec { Some(w) => is_phone(w), None => self.mob.cur && s.open.is_none() };
        if spec.is_some() && !here { self.mob.cur = false; return None; }
        let mine = |t: &Target| matches!(t, Target::Ref(r) if r.strip_prefix('e').and_then(|n| n.parse().ok()).is_some_and(|n: u32| self.mob.els.contains_key(&n)));
        let used = [&s.click, &s.double, &s.right, &s.drag, &s.scroll].into_iter().flatten().any(mine) || [&s.set, &s.into].into_iter().flatten().any(|r| mine(&Target::Ref(r.clone())));
        // 어느 화면에서나 같은 것은 그냥 한다
        let same = s.open.is_some() || s.focus.is_some() || s.wait_for.is_some() || s.key.as_deref().is_some_and(|k| matches!(k.to_lowercase().as_str(), "home" | "홈" | "recents" | "최근" | "notifications" | "알림"));
        if (here || used) && !same && let Err(e) = self.droid_same() { return Some(Err(e)); }
        let on = match [&s.click, &s.double, &s.right, &s.hover, &s.drag, &s.scroll].into_iter().flatten().next() {
            Some(Target::At([x, y])) if here => { let k = if self.mob.scale > 0.0 { self.mob.scale } else { return Some(Err("좌표를 쓰기 전에 shot을 먼저 하세요".into())) }; Some(On::At((*x as f64 / k) as i32, (*y as f64 / k) as i32)) }
            Some(Target::At(_)) => None,
            Some(Target::Ref(r)) if here && is_phone(r) => Some(On::Screen),
            Some(Target::Ref(r)) => match self.droid_on(r, here) { Ok(e) => e.map(|e| On::El(Box::new(e))), Err(e) => return Some(Err(e)) },
            None => match s.set.as_ref().or(s.into.as_ref()) {
                Some(r) => match self.droid_on(r, here) { Ok(e) => e.map(|e| On::El(Box::new(e))), Err(e) => return Some(Err(e)) },
                None => here.then_some(On::Screen),
            },
        };
        let Some(on) = on else { self.mob.cur = false; return None };
        (self.mob.cur, self.web.cur) = (true, None);
        Some(self.droid_do(s, on))
    }

    fn droid_gate(&mut self, names: &[String]) -> R<()> {
        let gates: Vec<Gate> = names.iter().map(|n| self.pol.gate_within(n, 60, To::Here)).collect();
        if let Some(i) = gates.iter().position(|g| *g == Gate::UserOnly) { return Err(format!("\"{}\"은(는) 사용자가 직접 눌러야 함", names[i])); }
        let Some(i) = gates.iter().position(|g| *g == Gate::Ask) else { return Ok(()) };
        let lines: Vec<String> = self.mob.now.items.iter().filter(|e| !e.secret && (e.kind != "button" || is_money(&e.name)))
            .map(|e| if e.value.is_empty() || e.value == e.name { e.name.clone() } else { format!("{}: {}", e.name, e.value) })
            .map(|l| squeeze(l.trim_start_matches(": "), 120)).filter(|l| !l.is_empty()).collect();
        let s = &self.mob.now;
        let place = if s.title.is_empty() || s.title == s.app { format!("폰 · {}", s.app) } else { format!("폰 · {} · {}", s.app, squeeze(&s.title, 60)) };
        self.consent(Consent { what: names[i].clone(), place, facts: facts(&lines) })
    }

    fn touch(&self, path: &[(i32, i32)], ms: u64, times: u32, hold: u64) -> R<()> {
        let path: Vec<[i32; 2]> = path.iter().map(|(x, y)| [*x, *y]).collect();
        self.droid("touch", json!({ "path": path, "ms": ms, "times": times, "hold": hold })).map(|_| ())
    }

    /// 몇 화면 밀렸는지. 밀었다고 답하고 그대로인 앱이 있어 정말 움직였는지 보고, 안 되면 손가락으로 민다.
    /// 틀이 여러 겹이면 내려갈 때는 바깥부터(제목이 먼저 접힌다), 올라갈 때는 안쪽부터.
    fn droid_scroll(&mut self, on: &On, down: bool, pages: u32, finger: bool) -> R<u32> {
        let order = |w: &Self| -> Vec<u64> {
            let main = &w.mob.now.rolls;
            let mut ids = match on { On::El(e) => e.roll.filter(|r| !main.contains(r)).map_or_else(|| if e.roll.is_some() { main.clone() } else { vec![] }, |r| vec![r]), _ => main.clone() };
            if !down { ids.reverse(); }
            ids
        };
        let push = |w: &Self, id: Option<u64>, finger: bool| w.droid("scroll", json!({ "node": id, "down": down, "pages": 1, "finger": finger }));
        let mut ids = order(self);
        let (mut at, mut lied, mut again) = (if finger { ids.len() } else { 0 }, finger || ids.is_empty(), true);
        for went in 0..pages {
            halted()?;
            loop {
                let was = self.mob.now.items.clone();
                let by = at >= ids.len();
                // 맨 위에서 손가락으로 더 당기면 새로고침이 된다. 모두 더 못 간다고 했으면 거기까지
                if by && !down && !lied { return Ok(went); }
                let v = match push(self, if by { ids.last().copied() } else { Some(ids[at]) }, by) {
                    // 그사이 목록이 새로 만들어졌다
                    Err(e) if again && e.contains("사라짐") && matches!(on, On::Screen) => { again = false; self.droid_read(true)?; ids = order(self); at = 0; continue }
                    r => r?,
                };
                self.droid_read(false)?;
                if moved(&was, &self.mob.now.items, down) { break; }
                if by { return Ok(went); }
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
        let need = |what: &str| el.clone().ok_or_else(|| format!("{what}에는 요소 번호가 필요함"));
        let at = matches!(on, On::At(..));

        for (t, right, times) in [(&s.click, false, 1), (&s.double, false, 2), (&s.right, true, 1)] {
            if t.is_none() { continue; }
            if matches!(on, On::Screen) { return Err("누를 요소 번호를 적으세요".into()); }
            let name = el.as_ref().map(|e| e.name.clone()).unwrap_or_default();
            if let Some(e) = &el {
                if name.len() == 1 && name.as_bytes()[0].is_ascii_digit() && is_pin_pad(&self.mob.now.items.iter().map(|e| (0, e.clone())).collect::<Vec<_>>()) { return Err("비밀번호 숫자판은 사용자가 직접 눌러야 함".into()); }
                let names = if e.names.is_empty() { vec![e.name.clone()] } else { e.names.clone() };
                if !right { self.droid_gate(&names)?; }
            }
            let short = squeeze(&name, 60);
            let node = el.as_ref().and_then(|e| if right { e.long } else { e.act });
            if let (Some(id), false, false, 1) = (node, s.mouse, at, times) {
                self.droid("act", json!({ "node": id, "do": if right { "long" } else { "click" } }))?;
                return Ok(format!("\"{short}\" {}", if right { "길게 누름" } else { "누름" }));
            }
            self.touch(&[spot], if right { HOLD } else { TAP }, times, 0)?;
            return Ok(format!("\"{short}\" 손가락으로 {}", if right { "길게 누름" } else { "누름" }));
        }
        if s.hover.is_some() { return Err("폰에는 올려 두기가 없음".into()); }
        if s.drag.is_some() {
            let to = match &s.to {
                Some(Target::At([x, y])) if self.mob.scale > 0.0 => ((*x as f64 / self.mob.scale) as i32, (*y as f64 / self.mob.scale) as i32),
                Some(Target::Ref(r)) => self.droid_on(r, true)?.ok_or("drag의 to에는 폰의 요소 번호가 필요함")?.center(),
                _ => return Err("drag에는 to가 필요함".into()),
            };
            self.touch(&[spot, to], 400, 1, if s.mouse { HOLD } else { 0 })?;
            return Ok("끌어 놓음".into());
        }
        if s.scroll.is_some() {
            // PC의 세 칸이 폰의 한 화면쯤이다
            let n = s.amount.unwrap_or(3).clamp(-60, 60);
            let pages = n.unsigned_abs().div_ceil(3).max(1);
            // 막 연 앱은 가라앉은 다음에
            if matches!(on, On::Screen) { self.droid_read(self.mob.seen.is_empty())?; }
            let went = self.droid_scroll(&on, n >= 0, pages, s.mouse)?;
            return Ok(if went < pages { format!("{went}화면. 끝까지 옴") } else { format!("{went}화면") });
        }
        if s.set.is_some() || s.r#type.is_some() && el.is_some() {
            let e = need("넣기")?;
            let text = s.text.as_deref().or(s.r#type.as_deref()).ok_or("set에는 text가 필요함")?;
            if e.secret { return Err("비밀번호 · 카드번호 같은 칸은 사용자가 직접 입력해야 함".into()); }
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
                if key == "enter" && let Some(e) = self.mob.now.items.iter().find(|e| e.kind != "edit" && e.line.contains("[포커스]")).cloned() { self.droid_gate(&e.names)?; }
            }
            self.droid("key", json!({ "key": key }))?;
            return Ok(key.into());
        }
        if let Some(what) = &s.open {
            let v = self.droid("open", json!({ "what": what }))?;
            (self.mob.now, self.mob.seen) = (Screen::default(), vec![]);
            return Ok(format!("phone \"{}\" {}", v["app"].as_str().unwrap_or(""), v["pkg"].as_str().unwrap_or("")));
        }
        if s.focus.is_some() { return self.droid("wake", json!({})).map(|_| "폰 화면을 켬".into()); }
        if s.close.is_some() { return Err("폰 앱은 key home으로 나가세요".into()); }
        if let Some(q) = &s.wait_for {
            let (t, low) = (Instant::now(), q.to_lowercase());
            let limit = Duration::from_millis(s.wait.unwrap_or(8000).min(60_000));
            let pick = replay::element(q);
            loop {
                halted()?;
                if self.droid_read(false).is_ok_and(|els| match &pick { Some(p) => any(p, &els), None => els.iter().any(|(_, e)| e.line.to_lowercase().contains(&low)) }) {
                    return Ok(format!("{}ms 만에 나타남", t.elapsed().as_millis()));
                }
                if t.elapsed() > limit { return Err("기다려도 나타나지 않음".into()); }
                sleep(300);
            }
        }
        Err("할 일이 없는 단계".into())
    }

    /// 글자가 들어갈 칸이 비밀번호 칸이면 멈춘다.
    fn droid_focus(&mut self) -> R<()> {
        let els = self.droid_read(false)?;
        if els.iter().any(|(_, e)| e.secret && e.line.contains("[포커스]")) { return Err("비밀번호 · 카드번호 같은 칸은 사용자가 직접 입력해야 함".into()); }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(nodes: Value) -> Vec<String> {
        elements(&json!({ "w": 1000, "h": 2000, "nodes": nodes })).into_iter().map(|e| e.line).collect()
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
        for t in ["비밀 번호", "OTP", "카드번호 16자리", "cvc"] { assert!(is_secret(t), "{t}"); }
        for t in ["검색", "opinion", "shopping", "메모"] { assert!(!is_secret(t), "{t}"); }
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
    fn knows_when_a_list_moved() {
        let el = |line: &str, y: i32, roll: Option<u64>| Item { line: line.into(), at: [0, y, 100, y + 50], roll, ..Item::default() };
        let page = |names: &[&str], from: i32, clock: &str| -> Vec<Item> {
            let list = names.iter().enumerate().map(|(i, n)| el(n, from + i as i32 * 50, Some(1)));
            [el(clock, 0, None)].into_iter().chain(list).collect()
        };
        let was = page(&["가", "나", "다"], 100, "12:40");
        assert!(!moved(&was, &page(&["가", "나", "다"], 100, "12:41"), true));
        assert!(!moved(&was, &page(&["가", "나 (새 글)", "다"], 100, "12:40"), true));
        assert!(moved(&was, &page(&["나", "다", "라"], 100, "12:40"), true));
        assert!(!moved(&was, &page(&["나", "다", "라"], 100, "12:40"), false));
        assert!(!moved(&was, &page(&["가", "나"], 160, "12:40"), true) && moved(&was, &page(&["가", "나"], 160, "12:40"), false));
        assert!(moved(&was, &page(&["라", "마", "바"], 100, "12:40"), true));
        assert!(!moved(&[], &[], true));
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
    fn phone_words() {
        for s in ["phone", "폰", "phone \"카카오톡\"", "phone \"*\" = \"com.a.b\""] { assert!(is_phone(s), "{s}"); }
        for s in ["w1", "t1", "chrome \"phone\"", "phonebook"] { assert!(!is_phone(s), "{s}"); }
    }
}

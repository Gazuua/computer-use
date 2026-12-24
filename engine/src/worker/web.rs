//! 크롬 탭. 읽고 누르는 일은 확장(extension/)이 하고, 무엇을 승인받을지는 여기서 정한다.
use super::*;
use crate::pick::Seen;
use serde_json::{Value, json};

/// 페이지가 바뀌었을 때 보여 줄 줄 수
const MOVED_LINES: usize = 200;

#[derive(Clone)]
struct WebEl { tab: u32, doc: String, id: u64, line: String, name: String, value: String, secret: bool, side: i64 }

#[derive(Default)]
pub(super) struct Web {
    /// 탭 번호 -> 크롬의 번호
    tabs: HashMap<u32, i64>,
    refs: HashMap<(u32, String, u64), u32>,
    els: HashMap<u32, WebEl>,
    /// 탭 하나의 주소 (기록용)
    host: String,
}

/// 세션마다 따로 두는 것.
#[derive(Default)]
pub(super) struct Mine {
    /// 지금 다루는 탭. 창을 다루기 시작하면 비운다
    pub cur: Option<u32>,
    seen: HashMap<u32, Vec<(u32, String)>>,
    /// 마지막으로 본 문서. 달라졌으면 페이지가 바뀐 것
    doc: HashMap<u32, String>,
    scale: HashMap<u32, f64>,
    /// 이번 do에서 새로 연 탭
    made: HashSet<u32>,
    /// 누른 뒤 페이지가 가라앉기를 아직 기다리지 않았다
    acted: bool,
}

impl Mine {
    pub fn start(&mut self) { self.made.clear(); self.acted = false; }
}

impl Web {
    pub fn host(&self) -> String { format!("chrome · {}", self.host) }
}

pub(super) struct Tab { n: u32, pub(super) title: String, pub(super) host: String, active: bool, front: bool, loading: bool }

struct Page { tab: Tab, doc: String, els: Vec<(u32, WebEl)> }

/// 단계가 가리키는 요소나 자리
enum On { El(Box<WebEl>), At(u32, f64, f64), Tab(u32) }

fn host(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    rest.split(['/', '?', '#']).next().unwrap_or("").rsplit('@').next().unwrap_or("").to_string()
}

fn number(spec: &str, letter: char) -> Option<u32> {
    spec.strip_prefix(letter).and_then(|n| n.parse().ok())
}

pub(super) fn is_url(s: &str) -> bool {
    let l = s.to_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

impl Tab {
    fn line(&self) -> String {
        let state = if self.front { " [앞]" } else if self.active { " [보이는 탭]" } else { "" };
        format!("t{} chrome \"{}\" {}{state}{}", self.n, squeeze(&self.title, 80), self.host, if self.loading { " [불러오는 중]" } else { "" })
    }
}

impl Worker {
    pub(super) fn chrome(&self, op: &str, args: Value) -> R<Value> {
        self.link.call(op, args, Duration::from_secs(if matches!(op, "open" | "settle" | "read" | "table") { 40 } else { 15 }))
    }

    pub(super) fn tab(&mut self, v: &Value) -> Tab {
        let id = v["id"].as_i64().unwrap_or(-1);
        let n = self.web.tabs.iter().find(|(_, t)| **t == id).map(|(n, _)| *n).unwrap_or_else(|| {
            let n = self.web.tabs.keys().max().unwrap_or(&0) + 1;
            self.web.tabs.insert(n, id);
            n
        });
        let is = |k: &str| v[k].as_bool().unwrap_or(false);
        Tab { n, title: v["title"].as_str().unwrap_or("").into(), host: host(v["url"].as_str().unwrap_or("")), active: is("active"), front: is("front"), loading: is("loading") }
    }

    pub(super) fn tab_lines(&mut self) -> Vec<String> {
        if !self.link.up() { return vec![]; }
        match self.chrome("tabs", json!({})) {
            Ok(v) => v.as_array().into_iter().flatten().map(|t| self.tab(t).line()).collect(),
            Err(e) => vec![format!("크롬 탭을 읽지 못함: {e}")],
        }
    }

    /// 탭을 가리키는 말이면 그 탭의 번호. 창이면 None.
    pub(super) fn tab_spec(&mut self, spec: &str) -> R<Option<u32>> {
        if let Some(n) = number(spec, 't') {
            return if self.web.tabs.contains_key(&n) { Ok(Some(n)) } else { Err(format!("{spec} 탭을 모름. look을 먼저 하세요")) };
        }
        if number(spec, 'w').is_some() || !self.link.up() { return Ok(None); }
        if let Some(p) = Pick::parse(spec) { return if p.is_tab() { self.find_tab(&p, spec).map(Some) } else { Ok(None) }; }
        let q = spec.to_lowercase();
        // 크롬이 아닌 앱이 먼저다. 크롬 창의 제목은 보이는 탭의 제목이라 탭으로 다룬다
        if win::find(spec).is_some_and(|w| w.app != "chrome" || "chrome".contains(&q)) { return Ok(None); }
        let tabs: Vec<Tab> = self.chrome("tabs", json!({}))?.as_array().into_iter().flatten().map(|t| self.tab(t)).collect();
        let hit = |t: &&Tab| t.title.to_lowercase().contains(&q) || t.host.to_lowercase().contains(&q);
        let found: Vec<&Tab> = tabs.iter().filter(hit).collect();
        Ok(found.iter().find(|t| t.front).or(found.iter().find(|t| t.active)).or(found.first()).map(|t| t.n))
    }

    pub(super) fn id(&self, tab: u32) -> R<i64> {
        self.web.tabs.get(&tab).copied().ok_or_else(|| format!("t{tab} 탭을 모름. look을 먼저 하세요"))
    }

    // ---- 보기 ----

    fn web_read(&mut self, tab: u32, all: bool) -> R<Page> {
        let mut v = self.chrome("read", json!({ "tab": self.id(tab)?, "all": all }))?;
        let t = self.tab(&v);
        self.web.host = t.host.clone();
        if self.web.els.len() > 60_000 { self.web.els.clear(); self.web.refs.clear(); self.me.web.seen.clear(); }
        let (mut els, mut main) = (vec![], String::new());
        for f in v["frames"].as_array_mut().into_iter().flatten() {
            let doc = f["doc"].as_str().unwrap_or("").to_string();
            if f["top"] == true { main = doc.clone(); }
            for i in f["items"].as_array().into_iter().flatten() {
                let s = |k: &str| i[k].as_str().unwrap_or("").to_string();
                let e = WebEl { tab, doc: doc.clone(), id: i["i"].as_u64().unwrap_or(0), line: s("l"), name: s("n"), value: s("v"), secret: i["s"] == true, side: i["p"].as_i64().unwrap_or(0) };
                let n = *self.web.refs.entry((tab, doc.clone(), e.id)).or_insert_with(|| { let n = self.next_ref; self.next_ref += 1; n });
                els.push((n, e));
            }
        }
        for (n, e) in &els { self.web.els.insert(*n, e.clone()); }
        Ok(Page { tab: t, doc: main, els })
    }

    fn web_keep(&mut self, p: &Page) {
        self.me.web.seen.insert(p.tab.n, p.els.iter().map(|(n, e)| (*n, e.line.clone())).collect());
        self.me.web.doc.insert(p.tab.n, p.doc.clone());
        self.me.web.cur = Some(p.tab.n);
    }

    pub(super) fn web_look(&mut self, tab: u32, all: bool, find: Option<&str>) -> R<String> {
        let p = self.web_read(tab, all)?;
        self.web_keep(&p);
        Ok(web_page(&p, find, LOOK_LINES))
    }

    pub(super) fn web_table(&mut self, spec: &str) -> R<String> {
        let tab = self.tab_spec(spec)?.ok_or_else(|| format!("크롬 탭을 못 찾음: {spec}"))?;
        self.chrome("table", json!({ "tab": self.id(tab)? })).map(|v| v.to_string())
    }

    pub(super) fn web_html(&mut self, r: &str, up: u32) -> R<String> {
        match self.web_ref(r) {
            Some(On::El(e)) => self.act(&e, "html", json!([e.id, up])).map(|v| v.as_str().unwrap_or("").to_string()),
            _ => Err(format!("크롬 탭의 요소 번호가 아님: {r}")),
        }
    }

    pub(super) fn web_shot(&mut self, tab: u32, max: u32) -> R<(String, Vec<u8>)> {
        let v = self.chrome("shot", json!({ "tab": self.id(tab)?, "max": max.clamp(200, 2576) }))?;
        let png = crate::phone::unhex(v["hex"].as_str().unwrap_or("")).ok_or("그림을 받지 못함")?;
        self.me.web.scale.insert(tab, v["scale"].as_f64().unwrap_or(1.0));
        self.me.web.cur = Some(tab);
        Ok((format!("t{tab} {}x{}", v["w"], v["h"]), png))
    }

    /// 하던 일이 끝나기를 기다렸다가 달라진 것만.
    pub(super) fn web_changes(&mut self, tab: u32, ok: bool) -> Vec<String> {
        let mut out = vec![];
        let now = match self.id(tab).and_then(|id| self.chrome("settle", json!({ "tab": id }))) {
            Ok(v) => { if v["slow"] == true { out.push("아직 불러오는 중".into()); } let t = self.tab(&v); if v["opened"] == true { out.push(format!("새 탭 t{}", t.n)); } t.n }
            Err(e) => {
                self.me.web.cur = None;
                match self.web_dialog(tab) { Some(d) if e.contains("알림 창") => out.push(format!("알림 창이 떠 있음\n{d}")), _ => out.push(e) }
                return out;
            }
        };
        let p = match self.web_read(now, false) { Ok(p) => p, Err(e) => { out.push(format!("t{now}: {e}")); return out } };
        let moved = self.me.web.doc.get(&now) != Some(&p.doc);
        let was = self.me.web.seen.get(&now).cloned().unwrap_or_default();
        let old: HashMap<u32, &String> = was.iter().map(|(n, l)| (*n, l)).collect();
        self.web_keep(&p);
        if moved {
            // 머리글과 메뉴는 페이지마다 같다. 앞 페이지에 있던 줄은 줄인다
            let had: HashSet<&String> = old.values().copied().collect();
            let all = p.els.len();
            let mut p = p;
            p.els.retain(|(_, e)| !had.contains(&e.line));
            let same = all - p.els.len();
            out.push(web_page(&p, None, MOVED_LINES));
            if same > 0 { out.push(format!("(앞 페이지에도 있던 {same}개는 줄임. look으로 다 볼 수 있음)")); }
            return out;
        }
        let mut lines: Vec<String> = p.els.iter().filter_map(|(n, e)| match old.get(n) {
            Some(o) if **o == e.line => None,
            Some(_) => Some(format!("~ e{n} {}", e.line)),
            None => Some(format!("+ e{n} {}", e.line)),
        }).collect();
        let kept: HashSet<u32> = p.els.iter().map(|(n, _)| *n).collect();
        let gone = old.keys().filter(|n| !kept.contains(n)).count();
        if gone > 0 { lines.push(format!("- 사라진 요소 {gone}개")); }
        // 정렬을 바꾸면 내용은 그대로고 차례만 달라진다
        let order: Vec<&(u32, WebEl)> = p.els.iter().filter(|(n, _)| old.contains_key(n)).collect();
        let first = was.iter().filter(|(n, _)| kept.contains(n)).zip(&order).position(|(a, b)| a.0 != b.0);
        if let Some(i) = first {
            lines.push("차례가 바뀜. 바뀐 곳부터:".into());
            lines.extend(order[i..].iter().take(20).map(|(n, e)| format!("  e{n} {}", e.line)));
        }
        if lines.is_empty() { out.push(if ok { "화면 변화 없음. 눌렀는데 그대로면 \"mouse\":true로" } else { "화면 변화 없음" }.into()); }
        let more = lines.len().saturating_sub(DIFF_LINES);
        out.extend(lines.into_iter().take(DIFF_LINES));
        if more > 0 { out.push(format!("… {more}개 더 바뀜. look으로 확인하세요")); }
        out
    }

    /// 크롬 창에서 그 탭이 보이는 창.
    fn web_window(&self, title: &str) -> Option<Hwnd> {
        let t = squeeze(title, 60);
        let list: Vec<Win> = win::list().into_iter().filter(|w| w.app == "chrome" && squeeze(&w.title, 200).starts_with(t.trim_end_matches('…'))).collect();
        list.iter().find(|w| w.front).or(list.first()).map(|w| w.hwnd)
    }

    /// 페이지가 띄운 알림 창(alert · confirm). 확장은 손댈 수 없어 Windows 쪽에서 읽고 누른다.
    fn web_dialog(&mut self, tab: u32) -> Option<String> {
        let v = self.chrome("tabs", json!({})).ok()?;
        let t = v.as_array()?.iter().map(|t| self.tab(t)).find(|t| t.n == tab)?;
        let w = self.web_window(&t.title)?;
        let els = self.read(w).ok()?;
        // 알림 창이 떠 있으면 크롬은 그것만 내준다
        if els.iter().filter(|(_, e)| e.useful(false)).count() > 12 { return None; }
        let v = View { els, pics: None };
        self.remember(w, &v);
        self.me.cur = Some(w);
        Some(self.page(w, &v, false, None, DIFF_LINES))
    }

    // ---- 하기 ----

    fn web_ref(&self, r: &str) -> Option<On> {
        if let Some(n) = number(r, 't') { return Some(On::Tab(n)); }
        number(r, 'e').and_then(|n| self.web.els.get(&n)).map(|e| On::El(Box::new(e.clone())))
    }

    /// 번호나 줄이 가리키는 크롬 요소. 앱에서 할 일이면 None.
    fn web_on(&mut self, r: &str, within: Option<u32>) -> R<Option<On>> {
        let Some(p) = Pick::parse(r) else { return Ok(self.web_ref(r)) };
        if within.or(self.me.web.cur).is_none() { return Ok(None); }
        self.web_find(&p, r, within).map(|e| Some(On::El(Box::new(e))))
    }

    /// 줄로 찾기. 누른 뒤라면 페이지가 가라앉고 나서, 나타나 자리를 잡을 때까지 기다린다.
    fn web_find(&mut self, p: &Pick, spec: &str, within: Option<u32>) -> R<WebEl> {
        let mut tab = within.or(self.me.web.cur).ok_or("어느 탭인지 in에 적으세요")?;
        if std::mem::take(&mut self.me.web.acted) && let Some(c) = self.me.web.cur && let Ok(v) = self.id(c).and_then(|id| self.chrome("settle", json!({ "tab": id }))) && v["opened"] == true {
            let n = self.tab(&v).n;
            self.me.web.made.insert(n);
            // 눌러서 새 탭이 열렸으면 그 탭에서 이어 한다
            if within.is_none() { tab = n; }
        }
        let (t, mut was, limit) = (Instant::now(), None, self.patience.unwrap_or(Duration::from_secs(8)));
        // 아무것도 하지 않은 화면이 그대로면 줄을 잘못 적은 것이다. 끝까지 기다리지 않는다
        let (mut last, mut since) = (vec![], Instant::now());
        loop {
            halted()?;
            // 넘어가는 중에는 읽지 못할 수 있다
            let why = match self.web_read(tab, false) {
                Err(e) => e,
                Ok(v) => match p.one(&seen(&v.els)) {
                    Err(e) => {
                        was = None;
                        // 시계처럼 글만 바뀌는 것은 치지 않는다
                        let ids: Vec<u32> = v.els.iter().map(|(n, _)| *n).collect();
                        if ids != last || v.tab.loading { (last, since) = (ids, Instant::now()); }
                        if self.opening && self.patience.is_none() && since.elapsed() > replay::HOPELESS { return Err(format!("{spec} {e}")); }
                        e
                    }
                    Ok(i) => {
                        let (n, e) = v.els[i].clone();
                        if was == Some(n) {
                            if !self.me.web.seen.contains_key(&tab) { self.web_keep(&v); }
                            return Ok(e);
                        }
                        was = Some(n);
                        sleep(50);
                        continue;
                    }
                },
            };
            if t.elapsed() > limit { return Err(format!("{spec} {why}")); }
            sleep(150);
        }
    }

    fn find_tab(&mut self, p: &Pick, spec: &str) -> R<u32> {
        let (t, limit) = (Instant::now(), self.patience.unwrap_or(Duration::from_secs(5)));
        loop {
            halted()?;
            let tabs = self.tabs()?;
            let new: Vec<bool> = tabs.iter().map(|t| self.me.web.made.contains(&t.n)).collect();
            match p.one_or_new(&tab_seen(&tabs), &new) {
                Ok(i) => return Ok(tabs[i].n),
                Err(e) if t.elapsed() > limit => return Err(format!("{spec} 탭 {e}")),
                Err(_) => sleep(150),
            }
        }
    }

    fn tabs(&mut self) -> R<Vec<Tab>> {
        Ok(self.chrome("tabs", json!({}))?.as_array().into_iter().flatten().map(|t| self.tab(t)).collect())
    }

    /// 지금 보이는지만 본다. 기다리지 않는다.
    pub(super) fn web_there(&mut self, p: &Pick, tab: Option<u32>) -> R<bool> {
        if p.is_tab() { return Ok(p.any(&tab_seen(&self.tabs()?))); }
        let tab = tab.or(self.me.web.cur).ok_or("어느 탭인지 in에 적으세요")?;
        Ok(p.any(&seen(&self.web_read(tab, false)?.els)))
    }

    /// 요소 번호를 다시 찾을 수 있는 줄로.
    pub(super) fn web_line_of(&mut self, n: u32) -> Option<(String, u32)> {
        let tab = self.web.els.get(&n)?.tab;
        let had: Vec<(u32, WebEl)> = self.me.web.seen.get(&tab)?.iter().filter_map(|(k, _)| Some((*k, self.web.els.get(k)?.clone()))).collect();
        let line = Pick::of(&seen(&had), had.iter().position(|(k, _)| *k == n)?);
        if !Pick::parse(&line).is_some_and(|p| p.counted()) { return Some((line, tab)); }
        // 같은 것이 여럿이면 몇째인지는 다시 읽어야 안다
        let els = self.web_read(tab, false).ok()?.els;
        let at = els.iter().position(|(k, _)| *k == n)?;
        Some((Pick::of(&seen(&els), at), tab))
    }

    /// 탭을 가리키는 줄. 제목은 자주 바뀌므로 주소로 정해지면 주소로 적는다.
    pub(super) fn tab_line_of(&mut self, tab: u32) -> Option<String> {
        let tabs = self.tabs().ok()?;
        let t = tabs.iter().find(|t| t.n == tab)?;
        let name = if tabs.iter().filter(|o| o.host == t.host).count() == 1 { "*".to_string() } else { crate::pick::escape(&t.title) };
        Some(format!("chrome \"{name}\" = \"{}\"", t.host))
    }

    /// 이 단계가 크롬 탭에서 할 일인지.
    pub(super) fn web_step(&mut self, s: &Step) -> Option<R<String>> {
        if s.verbs() == ["wait"] { return None; }
        if let Some(u) = &s.open {
            return (is_url(u) && self.link.up()).then(|| self.web_open(u, &s.r#in));
        }
        let within = match s.r#in.as_deref().or(s.focus.as_deref()).or(s.close.as_deref()).map(|w| self.tab_spec(w)) {
            Some(Err(e)) => return Some(Err(e)),
            Some(Ok(None)) => { self.me.web.cur = None; return None }
            Some(Ok(t)) => t,
            None => None,
        };
        let on = match [&s.click, &s.double, &s.right, &s.hover, &s.drag, &s.scroll].into_iter().flatten().next() {
            Some(Target::Ref(r)) => match self.web_on(r, within) { Ok(on) => on, Err(e) => return Some(Err(e)) },
            Some(Target::At([x, y])) => within.or(self.me.web.cur).map(|t| {
                let k = self.me.web.scale.get(&t).copied().unwrap_or(0.0);
                On::At(t, *x as f64 / k, *y as f64 / k)
            }),
            None => match s.set.as_ref().or(s.into.as_ref()) {
                Some(r) => match self.web_on(r, within) { Ok(on) => on, Err(e) => return Some(Err(e)) },
                None => within.or(self.me.web.cur).map(On::Tab),
            },
        };
        let Some(on) = on else { self.me.web.cur = None; return None };
        let tab = match &on { On::El(e) => e.tab, On::At(t, ..) | On::Tab(t) => *t };
        self.me.web.cur = Some(tab);
        let r = self.web_do(s, on, tab);
        self.me.web.acted = r.is_ok() && s.wait_for.is_none() && s.scroll.is_none();
        Some(r)
    }

    fn act(&self, e: &WebEl, f: &str, args: Value) -> R<Value> {
        self.chrome("act", json!({ "tab": self.id(e.tab)?, "doc": e.doc, "fn": f, "args": args }))
    }

    fn web_do(&mut self, s: &Step, on: On, tab: u32) -> R<String> {
        let text_of = |v: Value| v.as_str().unwrap_or("").to_string();
        // 사진의 좌표는 그 자리의 요소로 바꿔서 다룬다
        let on = match on {
            On::At(t, x, y) => {
                if !x.is_finite() { return Err("좌표를 쓰기 전에 shot을 먼저 하세요".into()); }
                let doc = self.me.web.doc.get(&t).cloned();
                let id = self.chrome("act", json!({ "tab": self.id(t)?, "doc": doc, "fn": "at", "args": [x, y] }))?;
                On::El(Box::new(WebEl { tab: t, doc: doc.unwrap_or_default(), id: id.as_u64().unwrap_or(0), line: String::new(), name: String::new(), value: String::new(), secret: false, side: 0 }))
            }
            o => o,
        };
        let el = |what: &str| match &on { On::El(e) => Ok((**e).clone()), _ => Err(format!("{what}에는 요소 번호가 필요함")) };

        for (t, right, times) in [(&s.click, false, 1), (&s.double, false, 2), (&s.right, true, 1)] {
            if t.is_none() { continue; }
            let e = el("누르기")?;
            let p = self.act(&e, "probe", json!([e.id]))?;
            let names = strings(&p["names"]);
            if !right { self.web_gate(&names, tab, match p["to"].as_str() { Some("cart") => To::Cart, Some("link") => To::Link, _ => To::Here })?; }
            let name = names.first().cloned().unwrap_or_default();
            if s.mouse || right {
                let (w, x, y) = self.web_spot(&e)?;
                if self.act(&e, "probe", json!([e.id]))?["names"] != p["names"] { return Err("누르기 직전에 이름이 바뀜. look을 다시 하세요".into()); }
                self.point(w, x, y)?;
                input::click(right, times)?;
                return Ok(format!("\"{}\" 마우스 클릭", squeeze(&name, 60)));
            }
            self.act(&e, "click", json!([e.id, names, times]))?;
            return Ok(format!("\"{}\" 누름", squeeze(&name, 60)));
        }
        if s.hover.is_some() {
            let e = el("올려 두기")?;
            if s.mouse { let (w, x, y) = self.web_spot(&e)?; self.point(w, x, y)?; } else { self.act(&e, "hover", json!([e.id]))?; }
            return Ok("올려 둠".into());
        }
        if s.drag.is_some() {
            let from = el("끌기")?;
            // 밀어서 결제하는 단추도 있고, 제자리에서 끌면 누르는 것과 같다
            let p = self.act(&from, "probe", json!([from.id]))?;
            self.web_gate(&strings(&p["names"]), tab, To::Here)?;
            let to = match &s.to { Some(Target::Ref(r)) => self.web_on(r, Some(tab))?, _ => None };
            let Some(On::El(to)) = to else { return Err("drag의 to에는 같은 탭의 요소 번호가 필요함".into()) };
            // 놓을 곳을 먼저 화면에 들이고, 끌 것의 자리는 마지막에 잰다
            self.web_spot(&to)?;
            let (w, x, y) = self.web_spot(&from)?;
            let (_, x2, y2) = self.web_spot(&to)?;
            if self.web_spot(&from)? != (w, x, y) { return Err("끌 것과 놓을 곳이 한 화면에 들어오지 않음".into()); }
            self.point(w, x, y)?;
            input::button(true)?;
            let moved = (1..=12).try_for_each(|i| { sleep(12); input::move_to(x + (x2 - x) * i / 12, y + (y2 - y) * i / 12) });
            sleep(60);
            input::button(false)?;
            self.cursor = input::cursor();
            return moved.map(|_| "끌어 놓음".into());
        }
        if s.scroll.is_some() {
            let n = s.amount.unwrap_or(3).clamp(-100, 100);
            let v = match &on {
                On::El(e) => self.act(e, "scroll", json!([e.id, n]))?,
                _ => self.chrome("act", json!({ "tab": self.id(tab)?, "fn": "scroll", "args": [null, n] }))?,
            };
            return Ok(format!("{n}칸, 위치 {}", text_of(v)));
        }
        if s.set.is_some() {
            let e = el("넣기")?;
            let text = s.text.as_deref().ok_or("set에는 text가 필요함")?;
            let now = text_of(self.act(&e, "set", json!([e.id, text]))?);
            return Ok(format!("\"{}\"에 넣음: \"{}\"", squeeze(&e.name, 40), squeeze(&now, 60)));
        }
        if let Some(text) = &s.r#type {
            let e = match &on {
                On::El(e) => (**e).clone(),
                _ => self.web_active(tab)?.ok_or("글을 넣을 칸이 없음. into에 번호를 적으세요")?.0,
            };
            let now = text_of(self.act(&e, "type", json!([e.id, text]))?);
            check_typed(text, &now)?;
            return Ok(format!("{}자 입력", text.chars().count()));
        }
        if let Some(combo) = &s.key {
            let c = combo.to_lowercase().replace(' ', "");
            let nav = match c.as_str() { "alt+left" => "back", "alt+right" => "forward", "f5" | "ctrl+r" => "reload", "ctrl+w" => "close", _ => "" };
            if !nav.is_empty() {
                self.chrome("nav", json!({ "tab": self.id(tab)?, "to": nav }))?;
                return Ok(match nav { "back" => "뒤로", "forward" => "앞으로", "reload" => "새로 고침", _ => "탭 닫음" }.into());
            }
            let at = self.web_active(tab)?;
            if at.as_ref().is_some_and(|(e, _)| e.secret) { return Err(OWN.into()); }
            if self.pol.asks_key("chrome", &c) { self.web_ask(combo, tab)?; }
            else if presses(&c) && let Some((_, names)) = &at { self.web_gate(names, tab, To::Here)?; }
            if s.mouse {
                let keys = input::parse(combo)?;
                let w = self.web_front(tab)?;
                win::check_front(w)?;
                input::press(&keys)?;
                return Ok(combo.clone());
            }
            let doc = at.map(|(e, _)| e.doc);
            return self.chrome("act", json!({ "tab": self.id(tab)?, "doc": doc, "fn": "key", "args": [combo] })).map(|_| combo.clone());
        }
        if s.close.is_some() {
            if s.new && !self.me.web.made.contains(&tab) { return Ok("전부터 열려 있던 탭이라 둠".into()); }
            self.chrome("nav", json!({ "tab": self.id(tab)?, "to": "close" }))?;
            self.me.web.cur = None;
            return Ok("탭 닫음".into());
        }
        if s.focus.is_some() {
            self.web_front(tab)?;
            if let Some(f) = &mut self.front { f.stay = true; }
            return Ok(format!("t{tab} 앞으로"));
        }
        if let Some(q) = &s.wait_for {
            let (t, wants) = (Instant::now(), replay::wants(q));
            let limit = Duration::from_millis(s.wait.unwrap_or(8000).min(60_000));
            loop {
                halted()?;
                // 넘어가는 중에는 읽지 못할 수 있다
                if self.web_read(tab, false).is_ok_and(|v| wants.iter().any(|(pick, q)| match pick { Some(p) => p.any(&seen(&v.els)), None => v.els.iter().any(|(_, e)| e.line.to_lowercase().contains(q)) })) {
                    return Ok(format!("{}ms 만에 나타남", t.elapsed().as_millis()));
                }
                if t.elapsed() > limit { return Err("기다려도 나타나지 않음".into()); }
                sleep(200);
            }
        }
        Err("할 일이 없는 단계".into())
    }

    fn web_open(&mut self, url: &str, within: &Option<String>) -> R<String> {
        let tab = match within { Some(w) => Some(self.tab_spec(w)?.ok_or_else(|| format!("탭이 아님: {w}"))?), None => None };
        let id = match tab { Some(t) => Some(self.id(t)?), None => None };
        let v = self.chrome("open", json!({ "url": url, "tab": id }))?;
        let t = self.tab(&v);
        if tab.is_none() { self.me.web.made.insert(t.n); }
        self.me.web.cur = Some(t.n);
        self.web.host = t.host.clone();
        Ok(t.line())
    }

    fn web_active(&mut self, tab: u32) -> R<Option<(WebEl, Vec<String>)>> {
        let v = self.chrome("active", json!({ "tab": self.id(tab)? }))?;
        let Some(doc) = v["doc"].as_str() else { return Ok(None) };
        let names = strings(&v["names"]);
        let e = WebEl { tab, doc: doc.into(), id: v["i"].as_u64().unwrap_or(0), line: String::new(), name: String::new(), value: String::new(), secret: v["secret"] == true, side: 0 };
        Ok(Some((e, names)))
    }

    fn web_gate(&mut self, names: &[String], tab: u32, to: To) -> R<()> {
        match strictest(names, |n| self.pol.gate_within(n, 60, to))? { Some(n) => self.web_ask(n, tab), None => Ok(()) }
    }

    fn web_ask(&mut self, what: &str, tab: u32) -> R<()> {
        // 무엇을 승인받는지 읽지 못하면 묻지도 않는다
        let p = self.web_read(tab, false)?;
        let lines: Vec<String> = p.els.iter().filter(|(_, e)| !e.secret).filter_map(|(_, e)| consent::told(e.line.starts_with("button"), &e.name, &e.value)).collect();
        self.consent(Consent { what: what.into(), place: format!("chrome · {} · {}", squeeze(&p.tab.title, 60), p.tab.host), facts: facts(&lines) })
    }

    /// 탭을 앞으로 가져오고 그 창을 찾는다. 진짜 마우스와 키보드를 쓸 때만 필요하다.
    fn web_front(&mut self, tab: u32) -> R<Hwnd> {
        self.take_front()?;
        let v = self.chrome("front", json!({ "tab": self.id(tab)? }))?;
        if let (Some(f), Some(t)) = (&mut self.front, v["was"].as_i64()) { f.tab.get_or_insert(t); }
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(2) {
            if let Some(w) = self.web_window(v["title"].as_str().unwrap_or("")) {
                win::activate(w)?;
                self.me.cur = Some(w);
                // 다른 창에 다 가려졌던 크롬은 앞에 와도 가려진 줄 알고 클릭을 버릴 때가 있다
                for ms in [150, 600] {
                    if self.chrome("awake", json!({ "tab": self.id(tab)?, "ms": ms }))? != false { break; }
                    win::nudge(w);
                }
                return Ok(w);
            }
            sleep(50);
        }
        Err("그 탭이 있는 크롬 창을 찾지 못함".into())
    }

    fn web_spot(&mut self, e: &WebEl) -> R<(Hwnd, i32, i32)> {
        let w = self.web_front(e.tab)?;
        let v = self.act(e, "place", json!([e.id]))?;
        let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
        let dpr = f("dpr");
        let r = win::web_view(w, (f("w") * dpr) as i32, (f("h") * dpr) as i32).ok_or("크롬 화면의 자리를 찾지 못함. 옆 패널이나 개발자 도구가 열려 있으면 닫으세요")?;
        Ok((w, r.left + (f("x") * dpr) as i32, r.top + (f("y") * dpr) as i32))
    }
}

fn strings(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().map(|n| n.as_str().unwrap_or("").to_string()).collect() }

fn seen(els: &[(u32, WebEl)]) -> Vec<Seen<'_>> {
    els.iter().map(|(_, e)| Seen { kind: e.line.split(' ').next().unwrap_or(""), name: &e.name, value: &e.value, line: &e.line }).collect()
}

fn tab_seen(tabs: &[Tab]) -> Vec<Seen<'_>> {
    tabs.iter().map(|t| Seen { kind: "chrome", name: &t.title, value: &t.host, line: "" }).collect()
}

/// 넘치면 지금 보이는 자리부터 보여 준다.
fn web_page(p: &Page, find: Option<&str>, max: usize) -> String {
    let q = find.map(str::to_lowercase);
    let list: Vec<&(u32, WebEl)> = p.els.iter().filter(|(_, e)| q.as_ref().is_none_or(|q| e.line.to_lowercase().contains(q))).collect();
    let mut out = vec![p.tab.line()];
    if list.is_empty() { out.push(if q.is_some() { "맞는 요소 없음".into() } else { "보이는 요소 없음. shot으로 확인하세요".to_string() }); }
    let from = if list.len() > max { list.iter().position(|(_, e)| e.side >= 0).unwrap_or(0).min(list.len() - max) } else { 0 };
    if from > 0 { out.push(format!("… 위로 {from}개. scroll로 올라가거나 --find로 좁히세요")); }
    out.extend(list.iter().skip(from).take(max).map(|(n, e)| format!("e{n} {}", e.line)));
    let more = list.len().saturating_sub(from + max);
    if more > 0 { out.push(format!("… 아래로 {more}개. scroll로 내려가거나 --find로 좁히세요")); }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        assert_eq!(host("https://www.coupang.com/np/search?q=a"), "www.coupang.com");
        assert_eq!(host("https://shop.test@evil.test:8443/a"), "evil.test:8443");
        assert_eq!(host("about:blank"), "about:blank");
        assert!(is_url("HTTPS://a.b") && !is_url("notepad") && !is_url("javascript:alert(1)"));
    }

    #[test]
    fn long_pages_start_at_the_screen() {
        let el = |i: u32| (i, WebEl { tab: 1, doc: "d".into(), id: i as u64, line: format!("text \"{i}번\""), name: String::new(), value: String::new(), secret: false, side: if i < 50 { -1 } else { 0 } });
        let p = Page { tab: Tab { n: 1, title: "가게".into(), host: "shop.test".into(), active: true, front: false, loading: false }, doc: "d".into(), els: (0..100).map(el).collect() };
        let t = web_page(&p, None, 10);
        assert!(t.starts_with("t1 chrome \"가게\" shop.test [보이는 탭]\n… 위로 50개") && t.contains("e50 ") && !t.contains("e49 ") && t.contains("아래로 40개"), "{t}");
        assert_eq!(web_page(&p, None, 100).lines().count(), 101);
        assert_eq!(web_page(&p, Some("77번"), 10).lines().count(), 2);
    }
}

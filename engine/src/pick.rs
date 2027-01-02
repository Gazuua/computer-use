//! 요소와 창을 번호 대신 `look`에 보이는 줄로 가리키기. 저장한 명령이 다음에도 같은 것을 찾게 한다.
//!
//! ```text
//! button "전송"            이름이 똑같은 것
//! item "홍길동, *"         *는 아무 글
//! edit = ""                이름 없는 빈 칸. 이름 뒤에 쓰면 이름과 내용이 모두 맞는 것
//! button "닫기" #2/3       같은 것 셋 가운데 둘째. 셋이 아니면 못 찾은 것으로 본다
//! button "닫기" #1/*       몇 개든 첫째
//! button "전송" [비활성]   그 상태일 때만
//! notepad "제목*"          창은 종류 자리에 앱 이름. 크롬 탭은 chrome
//! ```
//! 이름에 든 `"` `*` `\`는 앞에 `\`를 붙인다.

/// 요소의 종류. 여기 없는 말로 시작하면 창이다.
const KINDS: [&str; 24] = [
    "button", "edit", "check", "combo", "link", "item", "menu", "radio", "tab", "tree", "slider", "spinner", "doc", "text", "image", "header", "window", "group",
    "title", "dialog", "file", "table", "row", "cell",
];

/// `*`에서 자른 조각들. 하나뿐이면 똑같아야 한다.
type Glob = Vec<String>;

#[derive(Debug, Clone, PartialEq)]
pub struct Pick { kind: String, name: Option<Glob>, value: Option<Glob>, /** 몇째 / 모두 몇 개 (None이면 몇 개든) */ nth: Option<(usize, Option<usize>)>, states: Vec<String> }

/// 화면에 있는 것 하나.
pub struct Seen<'a> { pub kind: &'a str, pub name: &'a str, pub value: &'a str, pub line: &'a str }

fn tidy(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }

/// 글자 그대로 찾게 한다.
pub fn escape(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"").replace('*', "\\*") }

/// 여는 따옴표 다음부터 읽고, 닫는 따옴표 뒤에 남은 글을 함께 돌려준다.
fn quoted(s: &str) -> Option<(Glob, &str)> {
    let (mut out, mut it) = (vec![String::new()], s.char_indices());
    while let Some((i, c)) = it.next() {
        match c {
            '"' => {
                // "홈"* 처럼 별표를 밖에 적어도 같은 뜻으로 받는다
                let rest = &s[i + 1..];
                let Some(r) = rest.strip_prefix('*') else { return Some((out, rest)) };
                out.push(String::new());
                return Some((out, r));
            }
            '*' => out.push(String::new()),
            '\\' => out.last_mut()?.push(it.next()?.1),
            c => out.last_mut()?.push(c),
        }
    }
    None
}

fn fits(g: &Glob, s: &str) -> bool {
    let s = tidy(s);
    if let [one] = g.as_slice() {
        let one = tidy(one);
        // 긴 이름은 잘려서 나온다
        return one == s || s.strip_suffix('…').is_some_and(|cut| cut.chars().count() >= 100 && one.starts_with(cut));
    }
    // 앞뒤의 빈칸까지 맞춘다. "홍길동, *"가 "홍길동,"으로 줄면 안 된다
    let part = |p: &String| p.replace(['\n', '\r', '\t'], " ");
    let (first, last) = (part(&g[0]), part(&g[g.len() - 1]));
    let Some(mut rest) = s.strip_prefix(first.trim_start()) else { return false };
    for p in &g[1..g.len() - 1] {
        let p = part(p);
        match rest.find(&p) { Some(i) => rest = &rest[i + p.len()..], None => return false }
    }
    rest.ends_with(last.trim_end())
}

impl Pick {
    pub fn parse(s: &str) -> Option<Pick> {
        let s = s.trim();
        let end = s.find(['"', '=', '#', '[']).unwrap_or(s.len());
        let kind = s[..end].trim();
        if kind.is_empty() || !s[..end].ends_with(' ') { return None; }
        let mut p = Pick { kind: kind.into(), name: None, value: None, nth: None, states: vec![] };
        let mut rest = &s[end..];
        if let Some(r) = rest.strip_prefix('"') { let (g, r) = quoted(r)?; p.name = Some(g); rest = r.trim_start(); }
        if let Some(r) = rest.strip_prefix('=') { let (g, r) = quoted(r.trim_start().strip_prefix('"')?)?; p.value = Some(g); rest = r.trim_start(); }
        if let Some(r) = rest.strip_prefix('#') {
            let end = r.find(' ').unwrap_or(r.len());
            let (i, n) = r[..end].split_once('/')?;
            let (i, n): (usize, Option<usize>) = (i.parse().ok()?, if n == "*" { None } else { Some(n.parse().ok()?) });
            if i == 0 || n.is_some_and(|n| i > n) { return None; }
            p.nth = Some((i, n));
            rest = r[end..].trim_start();
        }
        while let Some(r) = rest.strip_prefix('[') { let (a, b) = r.split_once(']')?; p.states.push(format!("[{a}]")); rest = b.trim_start(); }
        (rest.is_empty() && (p.name.is_some() || p.value.is_some() || !p.states.is_empty())).then_some(p)
    }

    pub fn is_element(&self) -> bool { KINDS.contains(&self.kind.as_str()) }
    pub fn counted(&self) -> bool { self.nth.is_some() }
    /// 어느 앱이나 사이트인지. 요소면 None.
    pub fn place(&self) -> Option<String> {
        if self.is_tab() { return self.value.as_ref().filter(|g| g.len() == 1).map(|g| g[0].clone()); }
        (!self.is_element()).then(|| self.kind.clone())
    }
    /// 단추면 항목으로, 항목이면 단추로 바꿔 찾는 것
    pub fn swapped(&self) -> Option<Pick> {
        let kind = match self.kind.as_str() { "button" => "item", "item" => "button", _ => return None };
        Some(Pick { kind: kind.into(), ..self.clone() })
    }

    /// 별표 없이 적은 이름
    pub fn said(&self) -> Option<&str> { self.name.as_ref().filter(|g| g.len() == 1).map(|g| g[0].as_str()) }

    pub fn is_phone(&self) -> bool { self.kind.eq_ignore_ascii_case("phone") }
    pub fn is_tab(&self) -> bool { self.kind.eq_ignore_ascii_case("chrome") }

    fn hit(&self, s: &Seen) -> bool {
        self.kind.eq_ignore_ascii_case(s.kind)
            && match &self.name { Some(g) => fits(g, s.name), None => s.name.is_empty() }
            && self.value.as_ref().is_none_or(|g| fits(g, s.value))
            && self.states.iter().all(|w| s.line.contains(w.as_str()))
    }

    pub fn any(&self, all: &[Seen]) -> bool { all.iter().any(|s| self.hit(s)) }

    /// 딱 하나로 정해질 때만 그 자리. 아니면 까닭.
    pub fn one(&self, all: &[Seen]) -> Result<usize, String> {
        let hits: Vec<usize> = all.iter().enumerate().filter(|(_, s)| self.hit(s)).map(|(i, _)| i).collect();
        match (self.nth, hits.len()) {
            (Some((i, n)), have) if n.map_or(have >= i, |n| have == n) => Ok(hits[i - 1]),
            (None, 1) => Ok(hits[0]),
            (_, 0) => Err(self.near(all)),
            (Some((i, n)), have) => Err(format!("{}개여야 하는데 {have}개", n.unwrap_or(i))),
            (None, have) => Err(format!("{have}개라 하나로 정할 수 없음")),
        }
    }

    /// 하나로 정해지지 않으면 이번에 새로 뜬 것 가운데서. 같은 제목의 창이나 탭이 전부터 있을 수 있다.
    pub fn one_or_new(&self, all: &[Seen], new: &[bool]) -> Result<usize, String> {
        self.one(all).or_else(|e| {
            let mut hits = all.iter().enumerate().filter(|(i, s)| new[*i] && self.hit(s)).map(|(i, _)| i);
            match (self.nth, hits.next(), hits.next()) { (None, Some(i), None) => Ok(i), _ => Err(e) }
        })
    }

    /// 못 찾았을 때 고칠 실마리: 같은 종류 가운데 앞부분이 가장 비슷한 것들.
    fn near(&self, all: &[Seen]) -> String {
        let want = self.name.as_ref().map(|g| g[0].clone()).unwrap_or_default();
        let mut v: Vec<(usize, &str)> = all.iter().filter(|s| self.kind.eq_ignore_ascii_case(s.kind) && !s.name.is_empty())
            .map(|s| (s.name.chars().zip(want.chars()).take_while(|(a, b)| a == b).count(), s.name)).collect();
        v.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
        v.dedup();
        let v: Vec<String> = v.iter().take(4).map(|(_, n)| format!("\"{}\"", crate::uia::squeeze(n, 40))).collect();
        if v.is_empty() { "없음".into() } else { format!("없음. 비슷한 것: {}", v.join(" · ")) }
    }

    /// `all[at]`을 다시 찾을 수 있는 줄. 같은 것이 여럿이면 몇째인지 붙인다.
    pub fn of(all: &[Seen], at: usize) -> String {
        let s = &all[at];
        let nameless = s.line.split_once("[이름 없음: ").and_then(|(_, r)| r.split_once(']')).map(|(h, _)| h);
        let line = match (s.name, nameless) {
            ("", Some(h)) => format!("{} [이름 없음: {h}]", s.kind),
            ("", None) => format!("{} = \"{}\"", s.kind, escape(s.value)),
            (n, _) => format!("{} \"{}\"", s.kind, escape(n)),
        };
        let Some(p) = Pick::parse(&line) else { return line };
        let hits: Vec<usize> = all.iter().enumerate().filter(|(_, s)| p.hit(s)).map(|(i, _)| i).collect();
        let Some(i) = hits.iter().position(|i| *i == at).filter(|_| hits.len() > 1) else { return line };
        let nth = format!("#{}/{}", i + 1, hits.len());
        match nameless { Some(h) if s.name.is_empty() => format!("{} {nth} [이름 없음: {h}]", s.kind), _ => format!("{line} {nth}") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn see(l: &'static str) -> Seen<'static> {
        let p = Pick::parse(l).unwrap();
        let s = |g: Option<Glob>| -> &'static str { g.map(|g| &*g[0].clone().leak()).unwrap_or("") };
        Seen { kind: p.kind.clone().leak(), name: s(p.name), value: s(p.value), line: l }
    }

    #[test]
    fn reads_only_the_look_form() {
        for s in ["e12", "w1", "메모장", "완료", "", "\"전송\"", "button", "파일 \"a\" 저장됨", "button \"전송", "button \"a\" #3/2", "button \"a\" #0/2", "a=b"] { assert!(Pick::parse(s).is_none(), "{s}"); }
        for s in ["button \"전송\"", "edit = \"\"", "edit \"이름\" = \"홍*\"", "button \"닫기\" #2/3 [비활성]", "button [이름 없음: 아이콘]", "Windows Terminal \"a\""] { assert!(Pick::parse(s).is_some(), "{s}"); }
        assert!(Pick::parse("button \"a\"").unwrap().is_element() && !Pick::parse("notepad \"a\"").unwrap().is_element() && Pick::parse("chrome \"a\"").unwrap().is_tab());
    }

    #[test]
    fn finds_exactly_one() {
        let all = [see("button \"닫기\""), see("item \"엄마친구, 안녕, 오후 1:00\""), see("item \"엄마, 밥, 오후 2:00\""), see("button \"닫기\" [비활성]"), see("edit = \"\""), see("edit = \"친 글\""), see("edit \"검색\" = \"\"")];
        let one = |s: &str| Pick::parse(s).unwrap().one(&all);
        assert_eq!(one("item \"엄마, *\""), Ok(2));
        assert_eq!(one("item \"엄마, \"*"), Ok(2));
        assert!(one("item \"엄마*\"").unwrap_err().starts_with("2개라"));
        assert!(one("item \"엄마\"").unwrap_err().contains("비슷한 것: \"엄마"));
        assert!(one("button \"닫기\"").is_err());
        assert_eq!(one("button \"닫기\" #2/2"), Ok(3));
        assert!(one("button \"닫기\" #2/3").unwrap_err().contains("3개여야"));
        assert_eq!((one("button \"닫기\" #1/*"), one("button \"닫기\" #2/*"), one("item \"엄마, *\" #1/*")), (Ok(0), Ok(3), Ok(2)));
        assert!(one("button \"닫기\" #3/*").unwrap_err().contains("3개여야") && one("button \"없음\" #1/*").is_err() && Pick::parse("button \"a\" #0/*").is_none());
        assert_eq!(one("button \"닫기\" [비활성]"), Ok(3));
        assert_eq!(one("edit = \"\""), Ok(4));
        assert_eq!(one("edit = \"친*\""), Ok(5));
        assert_eq!(one("edit \"검색\""), Ok(6));
        assert!(one("link \"없는 것\"") == Err("없음".into()));
        let new = |s: &str, at: &[usize]| Pick::parse(s).unwrap().one_or_new(&all, &(0..all.len()).map(|i| at.contains(&i)).collect::<Vec<_>>());
        assert_eq!(new("button \"닫기\"", &[3, 4]), Ok(3));
        assert!(new("button \"닫기\"", &[0, 3]).is_err() && new("button \"닫기\"", &[4]).is_err());
    }

    #[test]
    fn globs() {
        let f = |p: &str, s: &str| fits(&quoted(&format!("{p}\"")).unwrap().0, s);
        assert!(f("a*c", "abc") && f("a*c", "ac") && !f("ab*bc", "abc") && f("*", "") && f("*b*", "abc") && !f("*x*", "abc"));
        assert!(f("홍길동, *", "홍길동, 안녕") && !f("홍길동, *", "홍길동,안녕"));
        assert!(f(r"별 \* 표", "별 * 표") && !f(r"별 \* 표", "별 a 표") && f(r#"\"말\""#, "\"말\""));
        let long = "가".repeat(130);
        assert!(f(&long, &format!("{}…", "가".repeat(120))) && !f(&long, "가…"));
    }

    #[test]
    fn writes_what_it_can_find_again() {
        let all = [see("button \"닫기\""), see("button \"닫기\""), see(r#"item "별 \* \"표\"""#), see("edit = \"\""), see("button [이름 없음: 아이콘]")];
        for i in 0..all.len() { let s = Pick::of(&all, i); assert_eq!(Pick::parse(&s).unwrap().one(&all), Ok(i), "{s}"); }
        assert_eq!(Pick::of(&all, 1), "button \"닫기\" #2/2");
    }
}

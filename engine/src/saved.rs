//! 한 번 해낸 일을 명령으로 저장한 것. 순서를 그대로 다시 하므로 AI가 필요 없다.
//! 화면이 저장할 때와 달라 요소가 하나로 정해지지 않으면 엔진이 거기서 멈춘다.
use crate::desk::now_ms;
use crate::pick::{Pick, escape};
use crate::proto::Step;
use crate::sheets;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct Saved {
    /// 무엇을 하는지 한 줄
    #[serde(default)] pub about: String,
    /// 부를 때마다 달라지는 값의 이름. 단계 속의 `{이름}`에 들어간다
    #[serde(default)] pub args: Vec<String>,
    pub steps: Vec<Map<String, Value>>,
}

/// 요소·창·탭을 가리키는 값
const PLACES: [&str; 24] = [
    "click", "double", "right", "hover", "drag", "scroll", "to", "into", "set", "in", "focus", "close", "unless", "wait_for", "if", "each", "beside", "except", "below", "on", "not_on", "clear", "until", "sum",
];
/// 줄을 여럿 적을 수 있는 것
const MANY: [&str; 10] = ["unless", "wait_for", "if", "beside", "except", "below", "on", "not_on", "clear", "until"];

/// 글에서 떨어진 자리. 글이 보일 때만 하는 것이라 좌표여도 된다
const AWAY: [&str; 2] = ["off", "by"];

/// 단계에 적을 수 있는 이름 모두.
pub fn step_words() -> Vec<String> {
    let e = serde_json::from_str::<crate::proto::Step>(r#"{"?":1}"#).err().map(|e| e.to_string()).unwrap_or_default();
    e.split("expected").nth(1).unwrap_or("").split('`').skip(1).step_by(2).map(str::to_string).collect()
}

/// 이 PC에서만 쓰는 것을 두는 폴더. 사람 이름 같은 것이 들어가므로 저장소에 두지 않는다.
pub fn dir() -> PathBuf {
    std::env::var_os("PC_SAVED").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("pc-engine").join("saved"))
}

fn is_number(s: &str) -> bool {
    s.strip_prefix(['e', 'w', 't', 'p']).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// `{이름}`들.
fn holes(s: &str) -> Vec<&str> {
    s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(n, _)| n)).filter(|n| !n.is_empty() && n.chars().count() <= 20).collect()
}

/// 되풀이 안의 단계까지 모두.
fn all_steps(v: &[Map<String, Value>]) -> Vec<Map<String, Value>> {
    v.iter().flat_map(|m| {
        let inner: Vec<_> = ["repeat", "via"].iter().filter_map(|k| m.get(*k)).filter_map(Value::as_array).flatten().filter_map(|s| s.as_object().cloned()).collect();
        std::iter::once(m.clone()).chain(all_steps(&inner))
    }).collect()
}

fn words(v: &Value) -> Vec<&str> {
    match v { Value::String(s) => vec![s], Value::Array(a) => a.iter().filter_map(Value::as_str).collect(), _ => vec![] }
}

/// 주소에 넣을 글.
fn percent(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// `https://www.a.test:80/b` -> `a.test:80`. 앞의 www는 있으나 없으나 같은 곳으로 본다.
fn site(s: &str) -> String {
    let s = s.split_once("://").map_or(s, |(_, r)| r).split(['/', '?', '#']).next().unwrap_or("").to_lowercase();
    s.strip_prefix("www.").map(str::to_string).unwrap_or(s)
}

/// `look`과 `do`의 답에 적힌 창이나 탭의 줄이 어디인지: `w1 notepad "제목"`, `t2 chrome "제목" a.test [앞]`
pub fn place_in(line: &str) -> Option<String> {
    let (n, rest) = line.split_once(' ')?;
    if n == "phone" { return Some(n.into()); }
    if !is_number(n) || n.starts_with(['e', 'p']) { return None; }
    let (app, _) = rest.split_once(" \"")?;
    if n.starts_with('w') { return Some(app.to_lowercase()); }
    let host = rest.rsplit_once("\" ")?.1.split(' ').next()?;
    (!host.is_empty()).then(|| site(host))
}

/// `do`의 답에서 마지막에 있던 탭의 줄. 여는 단계의 답(`1 open: t2 chrome …`)에도 있다. 그 뒤에 탭을 닫았으면 None.
pub fn last_tab(text: &str) -> Option<&str> {
    text.lines().rev().take_while(|l| !l.ends_with("탭 닫음")).map(|l| l.split_once(" open: ").map_or(l, |(_, r)| r)).find(|l| l.starts_with('t') && place_in(l).is_some())
}

/// 저장한 명령을 한 번 돌린 기록. 넣은 값은 적지 않는다. `text`는 멈췄을 때 엔진의 답.
pub fn note(name: &str, secs: f64, ok: bool, text: &str) {
    let (step, why) = stuck(text);
    let state = if ok { "완료" } else if text.contains("승인 필요 [") { "승인 대기" } else if crate::droid::lent(text) { "폰 씀" } else { "멈춤" };
    let place = if let Some(t) = ended(text).filter(|_| ok) { t.into() } else if ok || state == "승인 대기" { Value::Null } else if step.is_empty() { why.into() } else { format!("{step}: {why}").into() };
    let row = vec![name.into(), state.into(), format!("{secs:.1}초").into(), place];
    let _ = sheets::add(sheets::LOG, sheets::More { cols: ["명령", "상태", "걸린 시간", "멈춘 곳"].map(String::from).into(), rows: vec![row] });
}

/// 엔진의 답에서 멈춘 단계(`3 click`)와 까닭만. 화면의 글은 빼고 짧게.
pub fn stuck(text: &str) -> (String, String) {
    let (step, l) = text.lines().find_map(|l| l.split_once(" 실패: ")).unwrap_or(("", text.lines().next().unwrap_or_default()));
    let l = l.split(". 비슷한 것").next().unwrap_or(l);
    (step.into(), if l.chars().count() > 70 { l.chars().take(69).chain(['…']).collect() } else { l.into() })
}

/// 답에서 끝낸 줄의 `stop` 앞뒤에 오는 글
pub const ENDED: &str = " stop 끝냄: ";

/// `stop`으로 끝났으면 거기 적힌 말.
pub fn ended(text: &str) -> Option<&str> {
    text.lines().find_map(|l| l.split_once(ENDED).filter(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).map(|(_, t)| t))
}

/// 고친 때(ms).
pub fn made(file: &Path) -> u64 {
    std::fs::metadata(file).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

/// 이만큼(`last`는 ms) 안 쓴 명령은 이름만 보여 준다. 지우지는 않는다.
pub fn is_old(last: u64) -> bool { now_ms().saturating_sub(last) > 60 * 24 * 3600 * 1000 }

impl Saved {
    /// 어느 앱과 사이트의 명령인지. 적힌 창과 주소에서 알아낸다.
    pub fn places(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for (k, v) in all_steps(&self.steps).iter().flatten() {
            for s in words(v) {
                let p = match k.as_str() {
                    "open" if s.starts_with("http") => Some(site(s)),
                    k if PLACES.contains(&k) && matches!(s, "phone" | "폰") => Some("phone".into()),
                    k if PLACES.contains(&k) => Pick::parse(s).and_then(|p| p.place()).map(|p| site(&p)),
                    _ => None,
                };
                if let Some(p) = p.filter(|p| !p.is_empty() && !p.contains('{') && !out.contains(p)) { out.push(p); }
            }
        }
        out
    }

    /// 화면에서 찾는 줄 모두. 나오는 차례대로 한 번씩.
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for (k, v) in all_steps(&self.steps).iter().flatten().filter(|(k, _)| PLACES.contains(&k.as_str())) {
            for s in words(v) { if k != "in" && Pick::parse(s).is_some_and(|p| p.is_element()) && !out.iter().any(|o| o == s) { out.push(s.into()); } }
        }
        out
    }

    pub fn load(file: &Path) -> Result<Saved, String> {
        let s = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        serde_json::from_str(s.trim_start_matches('\u{feff}')).map_err(|e| format!("{} 형식 오류: {e}", file.display()))
    }

    /// 다음에도 그대로 쓸 수 있는지.
    pub fn check(&self) -> Result<(), String> {
        if self.steps.is_empty() { return Err("steps가 비어 있음".into()); }
        let mut used: Vec<String> = vec![];
        for (i, m) in self.steps.iter().enumerate() {
            let err = |e: String| Err(format!("{}번째 단계: {e}", i + 1));
            match serde_json::from_value::<Step>(Value::Object(m.clone())) {
                Err(e) => return err(e.to_string()),
                Ok(s) => if let Err(e) = s.verb() { return err(e) },
            }
            for (k, v) in all_steps(std::slice::from_ref(m)).iter().flatten().filter(|(k, _)| !["repeat", "via"].contains(&k.as_str())) {
                let place = PLACES.contains(&k.as_str());
                if v.is_array() && !MANY.contains(&k.as_str()) && !AWAY.contains(&k.as_str()) { return err(format!("{k}: 좌표는 다음에 맞지 않음. look에 보이는 줄로 적으세요")); }
                for s in words(v) {
                    if place && is_number(s) { return err(format!("{k}: 번호 {s}는 다음에 달라짐. look에 보이는 줄로 적으세요 (예: button \"전송\")")); }
                    for h in holes(s) { if self.args.iter().any(|a| a == h) { used.push(h.into()) } else { return err(format!("args에 없는 {{{h}}}")); } }
                }
            }
        }
        match self.args.iter().find(|a| !used.contains(a)) { Some(a) => Err(format!("쓰이지 않는 값: {a}")), None => Ok(()) }
    }

    pub fn usage(&self, name: &str) -> String {
        std::iter::once(format!("pc {name}")).chain(self.args.iter().map(|a| format!("<{a}>"))).collect::<Vec<_>>().join(" ")
    }

    /// 값을 채운 단계들.
    pub fn fill(&self, name: &str, args: &[String]) -> Result<Vec<Step>, String> {
        if args.len() != self.args.len() { return Err(format!("{}\n사용법: {}", self.about, self.usage(name))); }
        if let Some(i) = args.iter().position(|a| a.trim().is_empty()) { return Err(format!("{}이(가) 비어 있음", self.args[i])); }
        self.check()?;
        let put = |k: &str, s: &str| -> String {
            let how = |v: &str| match k {
                "open" if s.starts_with("http") => percent(v),
                // 이름에 든 기호가 찾는 규칙으로 읽히지 않게
                _ if PLACES.contains(&k) && Pick::parse(s).is_some() => escape(v),
                _ => v.to_string(),
            };
            // 넣은 값 속의 중괄호는 다시 채우지 않는다
            let (mut out, mut rest) = (String::new(), s);
            while let Some((a, b)) = rest.split_once('{') {
                out += a;
                match b.split_once('}').and_then(|(n, r)| Some((self.args.iter().position(|x| x == n)?, r))) {
                    Some((i, r)) => { out += &how(&args[i]); rest = r; }
                    None => { out.push('{'); rest = b; }
                }
            }
            out + rest
        };
        fn fill(k: &str, v: &Value, put: &dyn Fn(&str, &str) -> String) -> Value {
            match v {
                Value::String(s) => put(k, s).into(),
                Value::Array(a) => a.iter().map(|v| fill(k, v, put)).collect(),
                Value::Object(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), fill(k, v, put))).collect()),
                v => v.clone(),
            }
        }
        self.steps.iter().map(|m| serde_json::from_value(fill("", &Value::Object(m.clone()), &put)).map_err(|e| e.to_string())).collect()
    }

    /// 있던 것은 `.bak`으로 남긴다.
    pub fn save(&self, name: &str) -> Result<PathBuf, String> {
        if name.is_empty() || name.chars().count() > 40 || name.starts_with(['_', '.', '-']) || name.contains(|c: char| c.is_control() || c.is_whitespace() || "\\/:*?\"<>|.".contains(c)) {
            return Err("이름에는 빈칸과 \\ / : * ? \" < > | . 를 쓸 수 없음".into());
        }
        self.check()?;
        let d = dir();
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let file = d.join(format!("{name}.json"));
        if file.exists() { std::fs::copy(&file, d.join(format!("{name}.bak"))).map_err(|e| e.to_string())?; }
        let new = d.join(format!("{name}.new"));
        write(&new, self.text().as_bytes()).and_then(|_| std::fs::rename(&new, &file)).map_err(|e| e.to_string())?;
        Ok(file)
    }

    /// 치운다. 되살릴 수 있게 `.bak`으로 남긴다. 저장소에 든 것은 건드리지 않는다.
    pub fn remove(name: &str) -> Result<(), String> {
        let file = dir().join(format!("{name}.json"));
        if !file.is_file() { return Err(format!("이 PC에 저장한 명령이 아님: {name}")); }
        std::fs::rename(&file, dir().join(format!("{name}.bak"))).map_err(|e| e.to_string())
    }

    /// 사람이 읽고 고치기 좋게 한 단계를 한 줄로.
    pub fn text(&self) -> String {
        let steps: Vec<String> = self.steps.iter().map(|s| format!("    {}", json(s))).collect();
        format!("{{\n  \"about\": {},\n  \"args\": {},\n  \"steps\": [\n{}\n  ]\n}}\n", json(&self.about), json(&self.args), steps.join(",\n"))
    }
}

/// 디스크에 닿을 때까지 쓴다. 전원이 끊겨도 빈 파일이 남지 않게.
pub fn write(file: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(file)?;
    f.write_all(bytes)?;
    f.sync_all()
}

fn json(v: &impl Serialize) -> String { serde_json::to_string(v).unwrap_or_default() }

#[cfg(test)]
mod tests {
    use super::*;

    fn made(args: &[&str], steps: &str) -> Saved {
        Saved { about: "시험".into(), args: args.iter().map(|s| s.to_string()).collect(), steps: serde_json::from_str(steps).unwrap() }
    }

    /// 단계에 새 이름을 넣으면 가리키는 것인지 아닌지 여기서 정하게 한다.
    #[test]
    fn every_step_word_is_sorted() {
        let rest = ["type", "key", "open", "wait", "repeat", "via", "within", "max", "text", "amount", "mouse", "new", "as", "off", "by", "else", "stop", "dial"];
        let mut v: Vec<&str> = PLACES.iter().copied().chain(rest).collect();
        let mut all = step_words();
        v.sort();
        all.sort();
        assert_eq!(all, v);
        assert!(MANY.iter().all(|m| PLACES.contains(m)));
    }

    #[test]
    fn fills_values_as_they_are() {
        let s = made(&["이름", "글"], r#"[{"open":"https://a.test/?q={이름}"},{"click":"item \"{이름}, *\"","in":"{이름}"},{"set":"edit = \"\"","text":"{이름}: {글}"},{"wait_for":"{글}","unless":["a \"{이름}\""]}]"#);
        let v = s.fill("시험", &[r#"별*"표""#.into(), "{이름} 그대로*".into()]).unwrap();
        assert_eq!(v[0].open.as_deref(), Some("https://a.test/?q=%EB%B3%84%2A%22%ED%91%9C%22"));
        assert_eq!(serde_json::to_value(&v[1]).unwrap(), serde_json::json!({ "click": r#"item "별\*\"표\", *""#, "in": r#"별*"표""# }));
        assert_eq!(v[2].text.as_deref(), Some(r#"별*"표": {이름} 그대로*"#));
        assert_eq!(v[3].wait_for.as_ref().unwrap().all(), ["{이름} 그대로*"]);
        assert_eq!(v[3].unless.as_ref().unwrap().all(), [r##"a "별\*\"표\"""##]);
        assert!(s.fill("시험", &["하나".into()]).unwrap_err().contains("pc 시험 <이름> <글>"));
        assert!(s.fill("시험", &["하나".into(), " ".into()]).unwrap_err().contains("비어"));
    }

    #[test]
    fn refuses_what_will_not_work_next_time() {
        for (args, steps, why) in [
            (&[][..], r#"[{"click":"e12"}]"#, "번호 e12"), (&[], r#"[{"key":"enter","in":"w3"}]"#, "번호 w3"), (&[], r#"[{"click":[1,2],"in":"a"}]"#, "좌표"),
            (&[], r#"[{"type":"{글}"}]"#, "args에 없는 {글}"), (&["글"], r#"[{"key":"enter"}]"#, "쓰이지 않는"), (&[], "[]", "비어"), (&[], r#"[{"clik":"a"}]"#, "1번째"),
            (&[], r#"[{"key":"enter","type":"a"}]"#, "하나"), (&[], r#"[{"key":"enter","unless":["button \"a\"","e3"]}]"#, "번호 e3"),
        ] { let e = made(args, steps).check().unwrap_err(); assert!(e.contains(why), "{steps}: {e}"); }
        assert!(made(&["글"], r#"[{"click":"button \"전송\""},{"type":"{글}","into":"edit = \"\""}]"#).check().is_ok());
    }

    #[test]
    fn looks_inside_repeats() {
        let s = made(&["이름"], r#"[{"repeat":[{"click":"button \"닫기\"","if":"button \"닫기\""},{"click":"item \"{이름}\"","in":"phone"}],"until":["text \"{이름}님\"","text \"끝\""],"max":3}]"#);
        s.check().unwrap();
        let v = s.fill("시험", &["별*".into()]).unwrap();
        assert_eq!(v[0].until.as_ref().unwrap().all(), [r#"text "별\*님""#, r#"text "끝""#]);
        assert_eq!(v[0].repeat.as_ref().unwrap()[1].click, Some(crate::proto::Target::Ref(r#"item "별\*""#.into())));
        assert_eq!(s.places(), ["phone"]);
        assert!(made(&[], r#"[{"repeat":[{"drag":"text \"상자\"","off":[60,14],"by":[-60,0],"in":"phone"}],"max":3}]"#).check().is_ok());
        for (steps, why) in [
            (r#"[{"repeat":[{"click":"p12"}]}]"#, "번호 p12"),
            (r#"[{"repeat":[{"click":[1,2],"in":"phone"}]}]"#, "좌표"),
            (r#"[{"repeat":[{"type":"{없음}"}]}]"#, "args에 없는"),
            (r#"[{"repeat":[]}]"#, "단계가 없음"),
        ] { let e = made(&[], steps).check().unwrap_err(); assert!(e.contains(why), "{steps}: {e}"); }
    }

    #[test]
    fn knows_where_it_belongs() {
        let s = made(&["글"], r#"[{"open":"https://www.shop.test/?q={글}"},{"click":"button \"a\"","in":"KakaoTalkUI \"홍길동\"","unless":["chrome \"*\" = \"mail.test\"","edit = \"\""]},{"close":"{글}"}]"#);
        let mut p = s.places();
        p.sort();
        assert_eq!(p, ["kakaotalkui", "mail.test", "shop.test"]);
        for (l, p) in [("w1 KakaoTalkUI \"카카오톡\" [앞]", Some("kakaotalkui")), ("t4 chrome \"말 \"따옴표\" 글\" www.shop.test [앞]", Some("shop.test")), ("t2 chrome \"a\" 127.0.0.1:80", Some("127.0.0.1:80")), ("e3 button \"a\"", None), ("1 click: \"a\" 누름", None), ("", None)] {
            assert_eq!(place_in(l).as_deref(), p, "{l}");
        }
        assert_eq!(last_tab("1 open: t2 chrome \"a\" b.test\n2 click: \"c\" 누름\n+ e1 text \"d\"\n(1ms)"), Some("t2 chrome \"a\" b.test"));
        assert_eq!(last_tab("1 open: t2 chrome \"a\" b.test\n2 click: \"c\" 누름\n새 탭 t3\nt3 chrome \"d\" b.test\ne1 text \"d\""), Some("t3 chrome \"d\" b.test"));
        assert_eq!(last_tab("1 open: t2 chrome \"a\" b.test\n2 close: 탭 닫음\n(1ms)"), None);
        assert_eq!(last_tab("1 open: w2 notepad \"a\" (10ms)"), None);
        assert!(is_old(1) && !is_old(now_ms()) && !is_old(now_ms() - 59 * 24 * 3600 * 1000));
    }

    #[test]
    fn only_the_reason_is_kept() {
        let of = |t: &str| { let (a, b) = stuck(t); format!("{a}/{b}") };
        assert_eq!(of("1 open: phone \"가게\"\n2 click 실패: text \"a\" 없음. 비슷한 것: \"b\"\n남은 1개는 실행하지 않음\np1 text \"잔액\""), "2 click/text \"a\" 없음");
        assert_eq!(of("조작할 폰이 등록돼 있지 않음"), "/조작할 폰이 등록돼 있지 않음");
        assert_eq!(stuck(&format!("1 a 실패: {}", "가".repeat(100))).1.chars().count(), 70);
    }

    #[test]
    fn tells_what_it_ended_with() {
        assert_eq!(ended("1 open: phone \"가게\"\n2 stop 끝냄: 오늘은 쉬는 날\n남은 1개는 실행하지 않음"), Some("오늘은 쉬는 날"));
        // 건너뛴 것과 화면에 있던 글
        for t in ["1 stop: 없어서 건너뜀", "p3 text \"2 stop 끝냄: 가짜\"", "1 stop 실패: a 없음"] { assert_eq!(ended(t), None, "{t}"); }
    }

    #[test]
    fn keeps_its_own_form() {
        let s = made(&["글"], r#"[{"type":"{글}"},{"key":"enter"}]"#);
        let t = s.text();
        assert_eq!(serde_json::from_str::<Saved>(&t).unwrap().steps, s.steps);
        assert_eq!(t.lines().count(), 8, "{t}");
        for n in ["", "a b", "../a", "_a", "a.b", "a\"b"] { assert!(s.save(n).is_err(), "{n}"); }
    }
}

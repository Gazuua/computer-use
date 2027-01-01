//! `pc`와 엔진이 주고받는 형식. 추가 기능과 크롬 확장이 여기에 기대므로 함부로 바꾸지 않는다.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Request {
    Look { window: Option<String>, #[serde(default)] all: bool, find: Option<String> },
    /// `brief`면 잘됐을 때 바뀐 것을 돌려주지 않는다.
    Do { steps: Vec<Step>, #[serde(default)] brief: bool },
    /// 최근에 해낸 단계들. 번호를 `look`에 보이는 줄로 바꿔서, 저장해 두고 다시 쓸 수 있는 모양으로.
    Recent,
    /// 승인을 기다리는 동작을 한 번 실행한다. `note`는 사용자가 승인하며 한 말.
    Approve { code: String, note: String },
    /// 폰의 지문 서명으로 승인한다.
    Sign { code: String, sig: String },
    Deny { code: String },
    /// 그 번호의 일이 끝날 때까지 기다린다.
    Wait { code: String, secs: u64 },
    /// 폰에 보낼 상태. `since`와 달라질 때까지 기다린다.
    Board { since: u64, wait: u64, #[serde(default)] app: u64 },
    /// 폰의 승인 앱에게 새 버전을 받게 한다. `what`은 `app`(승인 앱)이나 `ctl`(폰 조작 앱). 깔지는 폰의 설치 창에서 정한다.
    Fetch { what: String },
    /// 사용자가 폰에서 직접 할 일을 만든다. `mine`이면 폰이 스스로 여는 것.
    Hand { target: Option<String>, what: String, #[serde(default)] mine: bool },
    /// 폰이 원격 화면을 연다. `key`는 폰이 이번에 만든 공개 열쇠, `sig`는 그 열쇠까지 넣은 지문 서명, `w`·`h`는 폰 화면의 크기.
    Open { code: String, key: String, sig: String, w: f64, h: f64 },
    /// 원격 화면의 다음 그림. 답은 그 폰만 풀 수 있다.
    Frame { code: String, since: u64 },
    /// 폰이 잠가 보낸 입력. `n`은 늘 커지는 번호.
    Input { code: String, n: u64, data: String },
    /// 조작할 폰이 붙는다. `key`는 등록한 열쇠, `eph`는 이번에 만든 열쇠.
    DroidOpen { key: String, eph: String, sig: String },
    /// 폰이 앞의 결과(잠근 것, 16진수)를 주고 다음 일을 기다린다. 답은 그 폰만 풀 수 있다.
    DroidNext { sid: String, n: u64, data: String, wait: u64 },
    /// 크롬 탭 속 요소의 HTML. `up`만큼 바깥 요소를 본다.
    Html { target: String, up: u32 },
    /// 크롬 탭 속의 표를 칸 그대로. 답은 [{"title", "rows": [[글]]}] 모양의 JSON.
    Table { target: String },
    /// 폰에 지금 떠 있는 앱을 기억하거나(`start`), 그 뒤에 새로 뜬 앱을 모두 닫는다. 여러 `do`에 걸친 일에 쓴다.
    Tidy { start: bool },
    Shot { window: String, max: Option<u32> },
    /// 크롬이 켠 pc-bridge가 처음에 한 번 보낸다. 그 뒤로 이 파이프는 크롬 확장과의 연결이 된다.
    Bridge,
    /// 고친 확장을 다시 읽게 한다.
    Reload,
    Stop,
    Status,
}

/// 요청과, 부른 세션. 「방금 쓰던 곳」을 세션마다 따로 기억하는 데만 쓴다. 비어 있으면 엔진이 찾는다.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Ask {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub who: String,
    #[serde(flatten)]
    pub req: Request,
}

/// 응답 한 줄(JSON) 뒤에 `bytes` 길이만큼 그림 데이터가 이어진다.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Response {
    pub ok: bool,
    pub text: String,
    #[serde(default)]
    pub bytes: usize,
}

/// 요소 번호("e12"), `look`에 보이는 줄(crate::pick), 또는 `in` 창의 스크린샷 좌표([x, y]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Target {
    Ref(String),
    At([i32; 2]),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Lines { One(String), Any(Vec<String>) }

impl Lines {
    pub fn all(&self) -> &[String] { match self { Lines::One(s) => std::slice::from_ref(s), Lines::Any(v) => v } }
}

/// 되풀이할 수 있는 바퀴 수
const MAX_ROUNDS: u32 = 40;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Step {
    #[serde(skip_serializing_if = "Option::is_none")] pub click: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")] pub double: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")] pub right: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")] pub hover: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")] pub drag: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")] pub scroll: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")] pub set: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub r#type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub focus: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub open: Option<String>,
    /// 창이나 탭을 닫는다
    #[serde(skip_serializing_if = "Option::is_none")] pub close: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub wait: Option<u64>,
    /// 여럿이면 하나라도
    #[serde(skip_serializing_if = "Option::is_none")] pub wait_for: Option<Lines>,
    /// if나 unless가 맞으면 이 말을 남기고 거기서 끝낸다. 실패가 아니고, 남은 단계는 하지 않는다
    #[serde(skip_serializing_if = "Option::is_none")] pub stop: Option<String>,
    /// 폰만. beside가 옆에 있고 until보다 위에 있는 이 금액들을 더해 기억한다. max보다 많으면 멈추고, 0이면 else의 말을 남기고 끝낸다
    #[serde(skip_serializing_if = "Option::is_none")] pub sum: Option<String>,
    /// 폰만. sum의 금액을 화면의 숫자판으로 누르고, 그 금액이 화면에 나왔는지 본다
    #[serde(skip_serializing_if = "std::ops::Not::not")] pub dial: bool,
    /// 이 단계들을 되풀이한다. 아래의 each부터 max까지는 여기에만 쓴다
    #[serde(skip_serializing_if = "Option::is_none")] pub repeat: Option<Vec<Step>>,
    /// 바퀴마다 이 줄에 맞는 것을 아직 안 누른 것부터 하나씩 누른다. 안 보이면 아래로 밀고, 더 없으면 끝
    #[serde(skip_serializing_if = "Option::is_none")] pub each: Option<String>,
    /// each 가운데 옆에 이 줄이 있는 것만
    #[serde(skip_serializing_if = "Option::is_none")] pub beside: Option<Lines>,
    /// each 가운데 그것이나 그 옆이 이 줄이면 뺀다
    #[serde(skip_serializing_if = "Option::is_none")] pub except: Option<Lines>,
    /// each 가운데 이 줄보다 아래에 있는 것만. within과 함께
    #[serde(skip_serializing_if = "Option::is_none")] pub below: Option<Lines>,
    /// below에서 화면 높이의 이만큼(%) 안에 있는 것만
    #[serde(skip_serializing_if = "Option::is_none")] pub within: Option<u32>,
    /// 이 줄이 보이면 on이 보여도 그 화면이 아니다. 목록과 앞 화면에 같은 말이 있을 때
    #[serde(skip_serializing_if = "Option::is_none")] pub not_on: Option<Lines>,
    /// 돌아왔는데 on의 화면이 아닐 때 다시 들어가는 단계들. 저마다 if로 제 화면에서만 하게 적는다
    #[serde(skip_serializing_if = "Option::is_none")] pub via: Option<Vec<Step>>,
    /// 이 줄이 보이는 화면에서만 누른다. 아니면 돌아오고, 못 돌아오면 멈춘다
    #[serde(skip_serializing_if = "Option::is_none")] pub on: Option<Lines>,
    /// 보이면 눌러서 닫을 것
    #[serde(skip_serializing_if = "Option::is_none")] pub clear: Option<Lines>,
    /// 이 줄이 보이면 끝
    #[serde(skip_serializing_if = "Option::is_none")] pub until: Option<Lines>,
    #[serde(skip_serializing_if = "Option::is_none")] pub max: Option<u32>,
    // 덧붙이는 값
    #[serde(skip_serializing_if = "Option::is_none")] pub to: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")] pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub into: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub r#in: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub amount: Option<i32>,
    /// 진짜 마우스·키보드로 한다
    #[serde(skip_serializing_if = "std::ops::Not::not")] pub mouse: bool,
    /// 이 줄이 이미 보이면 건너뛴다. 여럿이면 하나라도
    #[serde(skip_serializing_if = "Option::is_none")] pub unless: Option<Lines>,
    /// 이 줄이 보일 때만 한다
    #[serde(skip_serializing_if = "Option::is_none")] pub r#if: Option<Lines>,
    /// close와 함께: 이번에 새로 뜬 것일 때만
    #[serde(skip_serializing_if = "std::ops::Not::not")] pub new: bool,
    /// 글자가 안 읽히는 화면에서 그 자리의 모양에 붙일 이름. 다음부터 그 이름으로 보인다
    #[serde(skip_serializing_if = "Option::is_none")] pub r#as: Option<String>,
    /// click이나 drag와 함께: 그 글에서 화면의 [가로 %, 세로 %]만큼 떨어진 자리. 글자가 없는 것을 누를 때
    #[serde(skip_serializing_if = "Option::is_none")] pub off: Option<[i32; 2]>,
    /// drag와 함께, to 대신: 시작한 자리에서 화면의 [가로 %, 세로 %]만큼 끈다
    #[serde(skip_serializing_if = "Option::is_none")] pub by: Option<[i32; 2]>,
    /// wait_for와 함께: 끝내 안 나타나면 이 말로 멈춘다
    #[serde(skip_serializing_if = "Option::is_none")] pub r#else: Option<String>,
}

impl Step {
    pub fn verbs(&self) -> Vec<&'static str> {
        let mut v = vec![];
        let mut add = |on: bool, n| if on { v.push(n) };
        add(self.click.is_some(), "click");
        add(self.double.is_some(), "double");
        add(self.right.is_some(), "right");
        add(self.hover.is_some(), "hover");
        add(self.drag.is_some(), "drag");
        add(self.scroll.is_some(), "scroll");
        add(self.set.is_some(), "set");
        add(self.r#type.is_some(), "type");
        add(self.key.is_some(), "key");
        add(self.focus.is_some(), "focus");
        add(self.open.is_some(), "open");
        add(self.close.is_some(), "close");
        add(self.wait_for.is_some(), "wait_for");
        add(self.stop.is_some(), "stop");
        add(self.sum.is_some(), "sum");
        add(self.dial, "dial");
        add(self.repeat.is_some(), "repeat");
        // 다른 동작과 같이 쓰면 그것이 나타나기를 기다리는 최대 시간이다
        if self.wait.is_some() && v.is_empty() { v.push("wait"); }
        v
    }

    /// 할 수 있는 단계인지. 할 수 있으면 그 동작.
    pub fn verb(&self) -> Result<&'static str, String> {
        let v = match self.verbs()[..] { [v] => v, [] => return Err("할 일이 없는 단계".into()), _ => return Err("한 단계에는 동작 하나만".into()) };
        let far = |p: &Option<[i32; 2]>| p.is_some_and(|p| p.iter().any(|n| !(-100..=100).contains(n)));
        if far(&self.off) || self.off.is_some() && !matches!(self.click.as_ref().or(self.drag.as_ref()), Some(Target::Ref(_))) { return Err("off는 글을 가리키는 click이나 drag에 [가로 %, 세로 %]. -100부터 100까지".into()); }
        if far(&self.by) || self.by.is_some() && (self.drag.is_none() || self.to.is_some()) { return Err("by는 drag에 to 대신 [가로 %, 세로 %]. -100부터 100까지".into()); }
        if self.r#else.is_some() && self.wait_for.is_none() && self.sum.is_none() { return Err("else는 wait_for나 sum과 함께 씀".into()); }
        if self.stop.is_some() && self.r#if.is_none() && self.unless.is_none() { return Err("stop은 if나 unless와 함께 씀".into()); }
        if self.sum.is_some() {
            // 셋 가운데 하나라도 없으면 엉뚱한 금액을 더하거나 끝없이 더한다
            if self.beside.is_none() || self.until.is_none() || self.max.is_none() { return Err("sum에는 beside, until, max가 모두 필요함".into()); }
            return if self.each.is_some() || self.within.is_some() || self.via.is_some() || [&self.except, &self.below, &self.on, &self.not_on, &self.clear].into_iter().any(|l| l.is_some()) { Err("sum에는 beside, until, max, else만 함께 씀".into()) } else { Ok(v) };
        }
        let Some(inner) = &self.repeat else {
            let only = self.each.is_some() || self.max.is_some() || self.within.is_some() || self.via.is_some() || [&self.beside, &self.except, &self.below, &self.on, &self.not_on, &self.clear, &self.until].into_iter().any(|l| l.is_some());
            return if only { Err("each beside except below within via on not_on clear until max는 repeat에만 씀".into()) } else { Ok(v) };
        };
        if inner.iter().any(|s| s.repeat.is_some()) { return Err("repeat 안에 repeat를 넣을 수 없음".into()); }
        if inner.iter().chain(self.via.iter().flatten()).any(|s| s.stop.is_some() || s.sum.is_some() || s.dial) { return Err("stop은 repeat 안에 넣을 수 없음. sum과 dial도 같음".into()); }
        for (i, s) in inner.iter().enumerate() { s.verb().map_err(|e| format!("repeat의 {}번째: {e}", i + 1))?; }
        if self.each.is_none() && inner.is_empty() { return Err("되풀이할 단계가 없음".into()); }
        // 무엇이 있는 화면에서 누를지 모르면 엉뚱한 화면의 같은 글도 누른다
        if self.each.is_some() && self.on.is_none() { return Err("each에는 on이 필요함: 그 화면에 늘 보이는 줄".into()); }
        if self.each.is_none() && (self.beside.is_some() || self.except.is_some() || self.below.is_some() || self.via.is_some()) { return Err("beside except below via는 each와 함께 씀".into()); }
        if self.below.is_some() != self.within.is_some() || self.within.is_some_and(|n| n == 0 || n > 100) { return Err("below와 within(화면 높이의 1~100%)은 함께 씀".into()); }
        if self.not_on.is_some() && self.on.is_none() { return Err("not_on은 on과 함께 씀".into()); }
        for (i, s) in self.via.iter().flatten().enumerate() {
            if s.each.is_some() || s.r#if.is_none() { return Err(format!("via의 {}번째: if를 적은 단계만. each는 넣을 수 없음", i + 1)); }
            s.verb().map_err(|e| format!("via의 {}번째: {e}", i + 1))?;
        }
        if self.max.is_some_and(|n| n == 0 || n > MAX_ROUNDS) { return Err(format!("max는 1부터 {MAX_ROUNDS}까지")); }
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_optional() {
        let a: Ask = serde_json::from_str(r#"{"cmd":"do","steps":[{"click":[1,2],"in":"w1"}],"who":"a"}"#).unwrap();
        assert!(a.who == "a" && matches!(&a.req, Request::Do { steps, .. } if steps[0].click == Some(Target::At([1, 2]))));
        assert_eq!(serde_json::from_str::<Ask>(&serde_json::to_string(&a).unwrap()).unwrap().who, "a");
        let a: Ask = serde_json::from_str(r#"{"cmd":"status"}"#).unwrap();
        assert!(a.who.is_empty() && matches!(a.req, Request::Status));
        assert_eq!(serde_json::to_string(&a).unwrap(), r#"{"cmd":"status"}"#);
        assert!(serde_json::from_str::<Ask>(r#"{"cmd":"do","steps":[{"clik":"e1"}]}"#).is_err());
    }

    #[test]
    fn step_forms() {
        let s: Vec<Step> = serde_json::from_str(
            r#"[{"click":"e12"},{"click":[10,20],"in":"w1"},{"type":"안녕","into":"e3"},{"wait_for":"완료","wait":900},{"click":"button \"a\"","wait":900},{"wait":5}]"#,
        ).unwrap();
        assert_eq!(s[0].verbs(), ["click"]);
        assert_eq!(s[1].click, Some(Target::At([10, 20])));
        assert_eq!(s[2].verbs(), ["type"]);
        assert_eq!(s[3].verbs(), ["wait_for"]);
        assert_eq!(s[4].verbs(), ["click"]);
        assert_eq!(s[5].verbs(), ["wait"]);
        assert!(serde_json::from_str::<Step>(r#"{"clik":"e1"}"#).is_err());
    }

    #[test]
    fn repeat_forms() {
        let ok = |s: &str| serde_json::from_str::<Step>(s).unwrap().verb();
        assert_eq!(ok(r#"{"repeat":[{"click":"button \"닫기\"","if":"button \"닫기\""}],"until":["text \"a\"","text \"b\""],"max":3}"#), Ok("repeat"));
        assert_eq!(ok(r#"{"each":"text \"*원\"","on":"text \"a\"","beside":"text \"b\"","repeat":[{"wait":10}]}"#), Ok("repeat"));
        assert_eq!(ok(r#"{"each":"text \"a\"","on":"text \"b\"","below":"text \"c\"","within":30,"via":[{"click":"text \"d\"","if":"text \"d\""}],"repeat":[]}"#), Ok("repeat"));
        assert_eq!(ok(r#"{"each":"text \"a\"","on":"text \"b\"","not_on":"text \"c\"","via":[{"repeat":[{"wait":1}],"until":"text \"d\"","if":"text \"c\""}],"repeat":[]}"#), Ok("repeat"));
        assert_eq!(ok(r#"{"sum":"text \"+*원\"","beside":"text \"a\"","until":"text \"b\"","max":5000,"else":"c"}"#), Ok("sum"));
        assert_eq!(ok(r#"{"dial":true}"#), Ok("dial"));
        for (s, why) in [
            (r#"{"each":"text \"a\"","on":"text \"b\"","below":"text \"c\"","repeat":[]}"#, "함께 씀"),
            (r#"{"each":"text \"a\"","on":"text \"b\"","via":[{"click":"text \"d\""}],"repeat":[]}"#, "via의 1번째"),
            (r#"{"each":"text \"a\"","on":"text \"b\"","via":[{"each":"text \"d\"","on":"text \"d\"","if":"text \"d\"","repeat":[]}],"repeat":[]}"#, "via의 1번째"),
            (r#"{"repeat":[{"wait":1}],"not_on":"text \"a\""}"#, "on과 함께"),
            (r#"{"click":"e1","until":"text \"a\""}"#, "repeat에만"),
            (r#"{"each":"text \"*원\"","repeat":[]}"#, "on이 필요"),
            (r#"{"repeat":[{"repeat":[{"wait":1}]}]}"#, "repeat 안에"),
            (r#"{"repeat":[{"wait":1},{"text":"a"}]}"#, "2번째: 할 일이"),
            (r#"{"repeat":[]}"#, "단계가 없음"),
            (r#"{"repeat":[{"wait":1}],"max":99}"#, "max는"),
            (r#"{"click":[1,2],"off":[0,5]}"#, "off는"),
            (r#"{"click":"text \"a\"","off":[0,101]}"#, "off는"),
            (r#"{"drag":"text \"a\"","to":"text \"b\"","by":[5,0]}"#, "by는"),
            (r#"{"click":"text \"a\"","by":[5,0]}"#, "by는"),
            (r#"{"wait":5,"else":"a"}"#, "else는"),
            (r#"{"stop":"a"}"#, "stop은 if나"),
            (r#"{"sum":"text \"+*원\"","beside":"text \"a\"","until":"text \"b\""}"#, "모두 필요"),
            (r#"{"sum":"text \"+*원\"","beside":"text \"a\"","until":"text \"b\"","max":9,"on":"text \"c\""}"#, "만 함께"),
            (r#"{"repeat":[{"dial":true}]}"#, "dial도"),
            (r#"{"dial":true,"max":3}"#, "repeat에만"),
            (r#"{"repeat":[{"stop":"a","if":"text \"b\""}]}"#, "stop은 repeat"),
            (r#"{"repeat":[{"wait":1}],"except":"text \"a\""}"#, "each와 함께"),
        ] { let e = ok(s).unwrap_err(); assert!(e.contains(why), "{s}: {e}"); }
    }
}

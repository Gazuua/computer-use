//! `pc`와 엔진이 주고받는 형식. 추가 기능과 크롬 확장이 여기에 기대므로 함부로 바꾸지 않는다.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Request {
    Look { window: Option<String>, #[serde(default)] all: bool, find: Option<String> },
    Do { steps: Vec<Step> },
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
    Board { since: u64, wait: u64 },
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
    #[serde(skip_serializing_if = "Option::is_none")] pub wait_for: Option<String>,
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
    /// close와 함께: 이번에 새로 뜬 것일 때만
    #[serde(skip_serializing_if = "std::ops::Not::not")] pub new: bool,
    /// 글자가 안 읽히는 화면에서 그 자리의 모양에 붙일 이름. 다음부터 그 이름으로 보인다
    #[serde(skip_serializing_if = "Option::is_none")] pub r#as: Option<String>,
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
        // 다른 동작과 같이 쓰면 그것이 나타나기를 기다리는 최대 시간이다
        if self.wait.is_some() && v.is_empty() { v.push("wait"); }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_optional() {
        let a: Ask = serde_json::from_str(r#"{"cmd":"do","steps":[{"click":[1,2],"in":"w1"}],"who":"a"}"#).unwrap();
        assert!(a.who == "a" && matches!(&a.req, Request::Do { steps } if steps[0].click == Some(Target::At([1, 2]))));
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
}

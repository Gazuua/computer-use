//! 한 번 해낸 일을 명령으로 저장한 것. 순서를 그대로 다시 하므로 AI가 필요 없다.
//! 화면이 저장할 때와 달라 요소가 하나로 정해지지 않으면 엔진이 거기서 멈춘다.
use crate::pick::{Pick, escape};
use crate::proto::Step;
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
const PLACES: [&str; 14] = ["click", "double", "right", "hover", "drag", "scroll", "to", "into", "set", "in", "focus", "close", "unless", "wait_for"];

/// 이 PC에서만 쓰는 것을 두는 폴더. 사람 이름 같은 것이 들어가므로 저장소에 두지 않는다.
pub fn dir() -> PathBuf {
    std::env::var_os("PC_SAVED").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("pc-engine").join("saved"))
}

fn is_number(s: &str) -> bool {
    s.strip_prefix(['e', 'w', 't']).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// `{이름}`들.
fn holes(s: &str) -> Vec<&str> {
    s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(n, _)| n)).filter(|n| !n.is_empty() && n.chars().count() <= 20).collect()
}

fn words(v: &Value) -> Vec<&str> {
    match v { Value::String(s) => vec![s], Value::Array(a) => a.iter().filter_map(Value::as_str).collect(), _ => vec![] }
}

/// 주소에 넣을 글.
fn percent(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

impl Saved {
    pub fn load(file: &Path) -> Result<Saved, String> {
        let s = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        serde_json::from_str(s.trim_start_matches('\u{feff}')).map_err(|e| format!("{} 형식 오류: {e}", file.display()))
    }

    /// 다음에도 그대로 쓸 수 있는지.
    pub fn check(&self) -> Result<(), String> {
        if self.steps.is_empty() { return Err("steps가 비어 있음".into()); }
        let mut used: Vec<&str> = vec![];
        for (i, m) in self.steps.iter().enumerate() {
            let err = |e: String| Err(format!("{}번째 단계: {e}", i + 1));
            match serde_json::from_value::<Step>(Value::Object(m.clone())) {
                Err(e) => return err(e.to_string()),
                Ok(s) if s.verbs().len() != 1 => return err("동작은 한 단계에 하나".into()),
                Ok(_) => {}
            }
            for (k, v) in m {
                let place = PLACES.contains(&k.as_str());
                if v.is_array() && k != "unless" { return err(format!("{k}: 좌표는 다음에 맞지 않음. look에 보이는 줄로 적으세요")); }
                for s in words(v) {
                    if place && is_number(s) { return err(format!("{k}: 번호 {s}는 다음에 달라짐. look에 보이는 줄로 적으세요 (예: button \"전송\")")); }
                    for h in holes(s) { if self.args.iter().any(|a| a == h) { used.push(h) } else { return err(format!("args에 없는 {{{h}}}")); } }
                }
            }
        }
        match self.args.iter().find(|a| !used.contains(&a.as_str())) { Some(a) => Err(format!("쓰이지 않는 값: {a}")), None => Ok(()) }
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
        let fill = |k: &str, v: &Value| match v {
            Value::String(s) => put(k, s).into(),
            Value::Array(a) => a.iter().map(|v| v.as_str().map_or(v.clone(), |s| put(k, s).into())).collect(),
            v => v.clone(),
        };
        self.steps.iter().map(|m| {
            let m: Map<String, Value> = m.iter().map(|(k, v)| (k.clone(), fill(k, v))).collect();
            serde_json::from_value(Value::Object(m)).map_err(|e| e.to_string())
        }).collect()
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
        std::fs::write(&file, self.text()).map_err(|e| e.to_string())?;
        Ok(file)
    }

    /// 사람이 읽고 고치기 좋게 한 단계를 한 줄로.
    pub fn text(&self) -> String {
        let steps: Vec<String> = self.steps.iter().map(|s| format!("    {}", json(s))).collect();
        format!("{{\n  \"about\": {},\n  \"args\": {},\n  \"steps\": [\n{}\n  ]\n}}\n", json(&self.about), json(&self.args), steps.join(",\n"))
    }
}

fn json(v: &impl Serialize) -> String { serde_json::to_string(v).unwrap_or_default() }

#[cfg(test)]
mod tests {
    use super::*;

    fn made(args: &[&str], steps: &str) -> Saved {
        Saved { about: "시험".into(), args: args.iter().map(|s| s.to_string()).collect(), steps: serde_json::from_str(steps).unwrap() }
    }

    #[test]
    fn fills_values_as_they_are() {
        let s = made(&["이름", "글"], r#"[{"open":"https://a.test/?q={이름}"},{"click":"item \"{이름}, *\"","in":"{이름}"},{"set":"edit = \"\"","text":"{이름}: {글}"},{"wait_for":"{글}","unless":["a \"{이름}\""]}]"#);
        let v = s.fill("시험", &[r#"별*"표""#.into(), "{이름} 그대로*".into()]).unwrap();
        assert_eq!(v[0].open.as_deref(), Some("https://a.test/?q=%EB%B3%84%2A%22%ED%91%9C%22"));
        assert_eq!(serde_json::to_value(&v[1]).unwrap(), serde_json::json!({ "click": r#"item "별\*\"표\", *""#, "in": r#"별*"표""# }));
        assert_eq!(v[2].text.as_deref(), Some(r#"별*"표": {이름} 그대로*"#));
        assert_eq!(v[3].wait_for.as_deref(), Some("{이름} 그대로*"));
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
    fn keeps_its_own_form() {
        let s = made(&["글"], r#"[{"type":"{글}"},{"key":"enter"}]"#);
        let t = s.text();
        assert_eq!(serde_json::from_str::<Saved>(&t).unwrap().steps, s.steps);
        assert_eq!(t.lines().count(), 8, "{t}");
        for n in ["", "a b", "../a", "_a", "a.b", "a\"b"] { assert!(s.save(n).is_err(), "{n}"); }
    }
}

//! 무엇을 물어보고, 무엇을 사용자에게 맡기는지.
use serde::Deserialize;

/// 설치할 때 놓이는 기본 설정 파일.
pub const DEFAULT_FILE: &str = include_str!("../policy.toml");

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    /// 이 말로 끝나는 버튼은 누르기 전에 묻는다.
    pub ask: Vec<String>,
    /// 위의 말 가운데, 웹에서 다른 페이지로 넘어가기만 하는 링크면 묻지 않는 것. 쇼핑몰의 「구매하기」는 상품 페이지로 가는 링크일 때가 많다.
    pub link_ok: Vec<String>,
    /// 장바구니 페이지에서는 주문서로 넘어가기만 하므로 묻지 않는 것.
    pub cart_ok: Vec<String>,
    /// 이 말로 끝나는 버튼은 사용자만 누른다.
    pub user_only: Vec<String>,
    /// 누르기 전에 묻는 키. "앱:키" 꼴이고 앱 이름 끝에 *를 붙일 수 있다.
    pub ask_keys: Vec<String>,
    /// 디스크를 포맷하기 전에 묻는다. 터미널 명령과 포맷 창 모두.
    pub ask_format: bool,
    /// 승인이 필요할 때 PC 화면에도 창을 띄운다. 폰·대화 승인과 함께 쓰고 먼저 누른 쪽을 따른다.
    pub ask_window: bool,
    /// PC 승인 창을 띄워 두는 시간(초). 지나면 창만 닫히고 폰·대화 승인은 계속 기다린다. 0이면 제한 없음.
    pub ask_seconds: u64,
    /// 승인 요청이 살아 있는 시간(분). 0이면 제한 없음.
    pub approve_minutes: u64,
    /// 앱도 창을 앞에 두지 않고 조작한다. 못 하는 단계만 앞에서 하고 끝나면 쓰던 창을 돌려놓는다.
    pub background: bool,
    /// 앞에서 진짜 마우스·키보드를 쓰는 동안 사용자가 마우스를 움직이면 멈춘다.
    pub stop_on_mouse: bool,
    /// 긴급 정지. 한 번 더 누르면 풀린다.
    pub stop_key: String,
}

fn list(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            ask: list(&[
                "결제", "결제하기", "구매하기", "주문하기", "이체하기", "이체실행", "송금하기", "영구 삭제", "완전히 삭제", "휴지통 비우기",
                "pay", "buy now", "place order", "place your order", "complete purchase", "delete permanently", "empty recycle bin",
            ]),
            link_ok: list(&["구매하기", "buy now"]),
            cart_ok: list(&["구매하기", "주문하기"]),
            user_only: list(&["매수주문", "매도주문", "현금매수", "현금매도"]),
            ask_keys: list(&["explorer:shift+delete"]),
            ask_format: true,
            ask_window: true,
            ask_seconds: 0,
            approve_minutes: 0,
            background: true,
            stop_on_mouse: true,
            stop_key: "ctrl+alt+f10".into(),
        }
    }
}

/// 디스크를 통째로 지우는 명령이면 그 명령만 돌려준다. 앞의 프롬프트는 뺀다. 글로 알아보는 것이라 스크립트 파일 속까지는 모른다.
pub fn wipes_disk(line: &str) -> Option<String> {
    let diskpart = line.trim_start().to_lowercase().starts_with("diskpart>");
    line.split([';', '|', '&', '\n', '\r']).find_map(|part| {
        let words: Vec<&str> = part.split(|c: char| c.is_whitespace() || "(){}\"'`>".contains(c)).filter(|w| !w.is_empty()).collect();
        let low: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
        let drive = |w: &str| { let w = w.trim_end_matches('\\').as_bytes(); w.len() == 2 && w[0].is_ascii_alphabetic() && w[1] == b':' };
        let at = (0..low.len()).find(|&i| {
            let cmd = low[i].rsplit(['\\', '/']).next().unwrap_or("");
            let cmd = cmd.strip_suffix(".com").or(cmd.strip_suffix(".exe")).unwrap_or(cmd);
            let rest = &low[i + 1..];
            if i > 0 && matches!(low[i - 1].as_str(), "help" | "get-help" | "man" | "get-command") { return false; }
            match cmd {
                "format" => diskpart && i == 1 || rest.iter().any(|w| drive(w) || w.starts_with(r"\\?\volume") || w.starts_with(r"\\.\")),
                "clean" => diskpart && i == 1,
                "format-volume" | "clear-disk" | "wipefs" | "mke2fs" => true,
                "diskpart" => rest.iter().any(|w| w == "/s"),
                "dd" => rest.iter().any(|w| ["of=/dev/sd", "of=/dev/nvme", "of=/dev/hd", "of=/dev/vd", "of=/dev/disk"].iter().any(|d| w.starts_with(d))),
                c => c == "mkfs" || c.starts_with("mkfs."),
            }
        })?;
        Some(words[at..].join(" "))
    })
}

/// 사용자가 직접 넣어야 하는 칸. 크롬 확장(page.js)의 `secret`과 같은 말이다.
pub fn is_secret(label: &str) -> bool {
    let t: String = label.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    SECRET.iter().any(|w| t.contains(w)) || label.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|w| SECRET_WORD.contains(&w))
}

const SECRET: [&str; 10] = ["카드번호", "주민번호", "주민등록번호", "여권번호", "외국인등록", "인증번호", "보안카드", "비밀번호", "password", "passwd"];
const SECRET_WORD: [&str; 4] = ["cvc", "cvv", "otp", "pin"];

/// 이름이 여럿이면(보이는 글, 읽어 주는 이름, 안에 든 글) 가장 엄한 쪽을 따른다. 승인이 필요하면 그 이름.
pub fn strictest(names: &[String], gate: impl Fn(&str) -> Gate) -> Result<Option<&String>, String> {
    let gates: Vec<Gate> = names.iter().map(|n| gate(n)).collect();
    if let Some(i) = gates.iter().position(|g| *g == Gate::UserOnly) { return Err(format!("\"{}\"은(는) 사용자가 직접 눌러야 함", names[i])); }
    Ok(gates.iter().position(|g| *g == Gate::Ask).map(|i| &names[i]))
}

/// 웹에서 누르면 어디로 가는지. `Here`는 이 자리에서 바로 일어나는 것.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum To { Here, Link, Cart }

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gate { Free, Ask, UserOnly }

/// "삭제(D)...\tDel" -> "삭제"
fn clean(name: &str) -> String {
    let mut s = name.split('\t').next().unwrap_or("").trim().to_lowercase();
    if let (Some(a), true) = (s.rfind('('), s.ends_with(')') || s.contains(")...") || s.contains(")…"))
        && s[a..].chars().count() <= 7
    {
        s.truncate(a);
    }
    s.trim_end_matches(['.', '…', ' ']).to_string()
}

fn glob(pat: &str, name: &str) -> bool {
    let p = pat.to_lowercase();
    match p.strip_suffix('*') {
        Some(head) => name.starts_with(head),
        None => name == p,
    }
}

fn stem(exe: &str) -> String {
    let n = exe.to_lowercase();
    n.strip_suffix(".exe").map(str::to_string).unwrap_or(n)
}

impl Policy {
    pub fn load(path: &std::path::Path) -> Result<Policy, String> {
        match std::fs::read_to_string(path) {
            Ok(t) => toml::from_str(&t).map_err(|e| format!("policy.toml 오류: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Policy::default()),
            Err(e) => Err(format!("policy.toml을 못 읽음: {e}")),
        }
    }

    pub fn asks_key(&self, exe: &str, combo: &str) -> bool {
        let (n, k) = (stem(exe), combo.to_lowercase().replace(' ', "").replace("del", "delete").replace("deleteete", "delete"));
        self.ask_keys.iter().filter_map(|r| r.rsplit_once(':')).any(|(app, key)| glob(app, &n) && key.eq_ignore_ascii_case(&k))
    }

    pub fn gate(&self, name: &str) -> Gate {
        self.gate_within(name, 24, To::Here)
    }

    /// `max`자를 넘는 긴 글이 우연히 "삭제"로 끝나는 경우는 버튼이 아니다.
    pub fn gate_within(&self, name: &str, max: usize, to: To) -> Gate {
        let c = clean(name);
        if c.is_empty() || c.chars().count() > max { return Gate::Free; }
        let tight: String = c.chars().filter(|ch| !ch.is_whitespace()).collect();
        let hit = |w: &String| {
            let w = w.to_lowercase();
            if w.is_ascii() {
                c == w || c.starts_with(&format!("{w} "))
            } else {
                tight.ends_with(&w.chars().filter(|ch| !ch.is_whitespace()).collect::<String>())
            }
        };
        if self.user_only.iter().any(hit) { return Gate::UserOnly; }
        let ok: &[String] = match to { To::Here => &[], To::Link => &self.link_ok, To::Cart => &self.cart_ok };
        if ok.iter().any(hit) { return Gate::Free; }
        if self.ask.iter().any(hit) { return Gate::Ask; }
        Gate::Free
    }

    /// 승인을 물을 말을 잘못 읽었으면 바른 말로 고친다.
    pub fn mend(&self, name: &str) -> String {
        let c = clean(name);
        let like = |f: &dyn Fn(&str, &str) -> bool| self.user_only.iter().chain(&self.ask).filter(|w| !w.is_ascii() && f(&c, w)).max_by_key(|w| w.chars().count());
        // 똑같은 말이 있으면 그것부터
        let Some(w) = like(&|c, w| crate::eye::squash(c).ends_with(&crate::eye::squash(w))).or_else(|| like(&crate::eye::ends_like)) else { return name.into() };
        let t = crate::eye::squash(&c);
        let head: String = t.chars().take(t.chars().count() - crate::eye::squash(w).chars().count()).collect();
        if head.is_empty() { w.clone() } else { format!("{head} {w}") }
    }

    /// 사진에서 읽은 이름. 한두 낱자를 잘못 읽었어도 같은 말로 친다.
    pub fn gate_read(&self, name: &str) -> Gate {
        let g = self.gate_within(name, 60, To::Here);
        let c = clean(name);
        if g != Gate::Free || c.chars().count() > 60 { return g; }
        let hit = |w: &String| !w.is_ascii() && crate::eye::ends_like(&c, w);
        if self.user_only.iter().any(hit) { Gate::UserOnly } else if self.ask.iter().any(hit) { Gate::Ask } else { Gate::Free }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn misread_buttons_still_ask() {
        let p = Policy::default();
        for (n, w) in [("이제 하기", "이체하기"), ("이 체하기", "이체하기"), ("이세하기", "이체하기"), ("50,000원 이제하기", "50,000원 이체하기"), ("결제하기", "결제하기")] { assert_eq!((p.gate_read(n), p.mend(n).as_str()), (Gate::Ask, w), "{n}"); }
        for n in ["가져오기", "이체", "이제", "모으기 이자", "전체", "입출금 내역", "혜택"] { assert_eq!((p.gate_read(n), p.mend(n).as_str()), (Gate::Free, n), "{n}"); }
    }

    #[test]
    fn gates() {
        let p = Policy::default();
        for n in ["결제하기", "이체 실행", "송금하기", "지금 결제(P)", "영구 삭제(&D)...", "Pay now", "Buy now", "휴지통 비우기(B)", "주문하기\tF2"] {
            assert_eq!(p.gate(n), Gate::Ask, "{n}");
        }
        for n in ["현금매수", "매도 주문"] {
            assert_eq!(p.gate(n), Gate::UserOnly, "{n}");
        }
        for n in ["보내기", "전송", "삭제(D)", "Delete", "Send", "이체", "주문 내역", "PayPal", "저장", "",
                  "어제 회의에서 말한 물건은 내가 확인하고 나서 결제"] {
            assert_eq!(p.gate(n), Gate::Free, "{n}");
        }
    }

    #[test]
    fn disk_wiping_commands() {
        for (l, c) in [
            ("format d:", "format d:"), (r"PS C:\Users\user> format D: /fs:ntfs /q", "format D: /fs:ntfs /q"), (r"C:\Users\user>format.com e:", "format.com e:"),
            ("echo y | format q: /q", "format q: /q"), ("cmd /c \"format d: /y\"", "format d: /y"), (r"C:\Windows\System32\format.com d:\", r"C:\Windows\System32\format.com d:\"),
            ("Format-Volume -DriveLetter D", "Format-Volume -DriveLetter D"), ("Get-Disk 1 | Clear-Disk -RemoveData", "Clear-Disk -RemoveData"),
            ("DISKPART> clean", "clean"), ("DISKPART> format fs=ntfs quick", "format fs=ntfs quick"), ("diskpart /s a.txt", "diskpart /s a.txt"),
            ("$ sudo mkfs.ext4 /dev/sdb1", "mkfs.ext4 /dev/sdb1"), ("sudo dd if=a.iso of=/dev/sdb", "dd if=a.iso of=/dev/sdb"),
        ] { assert_eq!(wipes_disk(l).as_deref(), Some(c), "{l}"); }
        for l in [
            "", "format", "cargo fmt", "npm run format", "prettier --format json d:/a.json", "Get-Date -Format d", "git log --format=%H", "git clean -fd", "clean", "diskpart",
            "Get-Process | Format-Table", "help format d:", "Get-Help Format-Volume", "rm -rf build", "Remove-Item d:\\tmp -Recurse", "dd if=/dev/zero of=a.img", "dd if=a of=/dev/null",
        ] { assert_eq!(wipes_disk(l), None, "{l}"); }
    }

    #[test]
    fn strictest_name_wins() {
        let (p, v) = (Policy::default(), |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let f = |l: &[&str]| strictest(&v(l), |n| p.gate(n)).map(|n| n.cloned());
        assert_eq!(f(&["닫기", "바로 결제하기"]), Ok(Some("바로 결제하기".into())));
        assert_eq!(f(&["닫기", "확인"]), Ok(None));
        assert!(f(&["결제하기", "현금매수"]).is_err());
    }

    #[test]
    fn secret_fields() {
        for t in ["비밀 번호", "OTP", "카드번호 16자리", "cvc", "txt_pin", "새 Password"] { assert!(is_secret(t), "{t}"); }
        for t in ["검색", "opinion", "shopping", "메모", "Pinterest"] { assert!(!is_secret(t), "{t}"); }
        // 크롬 확장도 같은 칸을 막는다
        let js = include_str!("../../extension/page.js");
        let line: String = js.lines().find(|l| l.contains("return /카드")).unwrap().replace("\\s*", "").replace("(등록)?", "");
        for w in SECRET.iter().chain(&SECRET_WORD) { assert!(line.contains(w) || *w == "주민등록번호", "{w}"); }
    }

    #[test]
    fn links_to_a_product_page() {
        let p = Policy::default();
        assert_eq!(p.gate_within("구매하기", 60, To::Link), Gate::Free);
        assert_eq!(p.gate_within("구매하기", 60, To::Here), Gate::Ask);
        assert_eq!(p.gate_within("총 1개 상품 구매하기", 60, To::Cart), Gate::Free);
        assert_eq!(p.gate_within("5,890원 결제하기", 60, To::Cart), Gate::Ask);
        for n in ["결제하기", "주문하기", "총 2개 상품 84,300원 결제하기"] { assert_eq!(p.gate_within(n, 60, To::Link), Gate::Ask, "{n}"); }
        assert_eq!(p.gate_within("현금매수", 60, To::Cart), Gate::UserOnly);
    }

    #[test]
    fn keys() {
        let p = Policy::default();
        assert!(p.asks_key("explorer.exe", "Shift+Del") && p.asks_key("explorer", "shift+delete"));
        assert!(!p.asks_key("explorer", "delete") && !p.asks_key("KakaoTalk", "enter"));
        let q: Policy = toml::from_str(r#"ask_keys = ["kakaotalk*:enter"]"#).unwrap();
        assert!(q.asks_key("KakaoTalkUI.exe", "Enter") && !q.asks_key("notepad", "enter"));
    }

    #[test]
    fn shipped_file_matches_defaults() {
        assert_eq!(toml::from_str::<Policy>(DEFAULT_FILE).unwrap(), Policy::default());
    }

    #[test]
    fn typo_in_policy_is_an_error() {
        assert!(toml::from_str::<Policy>("aks = []").is_err());
    }
}

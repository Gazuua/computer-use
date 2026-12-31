//! 승인: 무엇을 물을지 정하고, 묻고, 승인받은 것을 이어서 한다.
use super::*;

/// 무엇을 승인받는지. 화면에 있던 금액과 받는 사람까지 같아야 같은 승인으로 본다.
#[derive(Clone, PartialEq)]
pub(super) struct Consent { pub what: String, pub place: String, pub facts: Vec<String> }

/// `who`는 이 일을 시킨 세션. 승인은 다른 곳(폰, PC 화면)에서 올 수 있다.
pub(super) struct Pending { pub card: Card, need: Consent, steps: Vec<Step>, who: String }

/// 승인 화면에 보여 줄 줄 수. 넘치면 몇 개가 더 있는지 적는다.
const FACTS: usize = 30;

/// 금액, 그리고 누구에게·무엇을 사는지 적힌 줄만 고른다. 이름표만 있는 줄은 다음 줄과 잇는다.
pub(super) fn facts(lines: &[String]) -> Vec<String> {
    const LABEL: [&str; 9] = ["받는", "받으실", "예금주", "수취인", "입금", "수수료", "계좌", "상품명", "주문상품"];
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < lines.len() {
        let l = &lines[i];
        let label = LABEL.iter().any(|w| l.contains(w));
        let bare = label && l.chars().count() <= 12 && !l.contains(": ") && !l.chars().any(|c| c.is_ascii_digit());
        let count = l.contains("수량") && l.chars().any(|c| c.is_ascii_digit()) && l.chars().count() <= 30;
        let line = match lines.get(i + 1) {
            _ if count && i > 0 && !is_money(&lines[i - 1]) => format!("상품: {} ({l})", lines[i - 1]),
            Some(next) if bare => { i += 1; format!("{l}: {next}") }
            // 표처럼 금액만 따로 있으면 앞의 이름표와 잇는다
            _ if is_amount(l) && i > 0 && is_label(&lines[i - 1]) => format!("{}: {l}", lines[i - 1]),
            _ if label || is_money(l) => l.clone(),
            _ => { i += 1; continue }
        };
        if !out.contains(&line) { out.push(line); }
        i += 1;
    }
    // 폰에서 먼저 보여야 하는 것: 무엇을·누구에게, 모두 얼마
    let first = |l: &String| if ["상품: ", "받는", "받으실", "예금주", "수취인"].iter().any(|w| l.starts_with(w)) { 0 } else if ["총 결제", "최종 결제", "결제 금액", "결제금액", "합계"].iter().any(|w| l.contains(w)) && is_money(l) { 1 } else { 2 };
    out.sort_by_key(first);
    out
}

pub(super) fn is_money(line: &str) -> bool {
    line.chars().any(|c| c.is_ascii_digit()) && ["원", "₩", "$", "KRW", "USD"].iter().any(|m| line.contains(m))
}

/// "12,900원"처럼 금액뿐인 줄.
fn is_amount(line: &str) -> bool {
    is_money(line) && line.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || "원₩$,.+-−KRWUSD".contains(c))
}

fn is_label(line: &str) -> bool {
    line.chars().count() <= 16 && !line.contains(':') && !line.chars().any(|c| c.is_ascii_digit())
}

/// 승인 화면에 옮겨 적을 한 줄. 단추는 금액이 적힌 것만.
pub(super) fn told(button: bool, name: &str, value: &str) -> Option<String> {
    if button && !is_money(name) { return None; }
    let l = if value.is_empty() || value == name { name.to_string() } else { format!("{name}: {value}") };
    Some(squeeze(l.trim_start_matches(": "), 120)).filter(|l| !l.is_empty())
}

/// 초점이 있는 단추를 누르는 키인지. shift나 ctrl을 함께 눌러도 눌린다.
pub(super) fn presses(combo: &str) -> bool { matches!(combo.rsplit('+').next().unwrap_or(""), "enter" | "return" | "space") }

/// 앱의 것을 누르면 승인을 물을 이름.
fn asks(pol: &Policy, t: &Told) -> R<Option<String>> {
    // 긴 글이 우연히 「결제」로 끝나는 목록 줄은 단추가 아니다
    let max = if t.button { 60 } else { 24 };
    Ok(strictest(&t.names, |n| pol.gate_within(n, max, To::Here))?.cloned())
}

/// 키가 무엇을 누르는지. `combo`는 소문자로, 빈칸 없이.
#[derive(Debug, PartialEq)]
enum Hits {
    /// 그 앱에서 묻기로 정한 키
    Listed,
    /// 초점이 놓인 것
    Focused,
    /// 이름에 이 글이 든 것. Alt+P로 눌리는 「결제(P)」
    Lettered(String),
    Nothing,
}

fn hits(pol: &Policy, exe: &str, combo: &str) -> Hits {
    if pol.asks_key(exe, combo) { Hits::Listed }
    else if presses(combo) { Hits::Focused }
    else if let Some(k) = combo.strip_prefix("alt+").filter(|k| k.len() == 1) { Hits::Lettered(format!("({k})")) }
    else { Hits::Nothing }
}

/// 드라이브를 포맷하는 창인지. 탐색기·디스크 관리의 「포맷 …」 창과 설정의 포맷 확인. `els`는 그 창에 든 것의 종류와 이름.
fn formats<'a>(title: &str, name: &str, els: impl Fn() -> Vec<(&'a str, String)>) -> bool {
    let is = |s: &str| { let s = s.trim().to_lowercase(); ["포맷", "format"].iter().any(|k| s == *k || s.starts_with(&format!("{k} ")) || s.starts_with(&format!("{k}("))) };
    if !is(title) && !is(name) { return false; }
    // 파일 시스템을 고르는 칸이 있어야 포맷 창이다. 끝났다는 알림 창에는 없다
    let els = els();
    els.iter().any(|(k, _)| *k == "combo") && (is(title) || els.iter().any(|(k, n)| *k == "button" && ["취소", "cancel"].contains(&n.to_lowercase().as_str())))
}

impl Worker {
    /// 앱의 것을 누르기 전에.
    pub(super) fn gate(&mut self, t: &Told, w: Hwnd) -> R<()> {
        let starts = |n: &String| ["시작", "확인", "포맷", "start", "ok", "format"].contains(&n.split('(').next().unwrap_or("").trim().to_lowercase().as_str());
        if t.names.iter().any(|n| starts(n) && self.format_window(w, n)) { return self.ask(&format!("디스크 포맷: {}", win::title(w)), w); }
        match asks(&self.pol, t)? { Some(n) => self.ask(&n, w), None => Ok(()) }
    }

    /// 지금 Enter를 치면 디스크를 지우는 명령이 실행되는지. `more`는 이제 칠 글.
    fn gate_command(&mut self, w: Hwnd, more: &str) -> R<()> {
        if !self.pol.ask_format { return Ok(()); }
        let typed = if self.typed.0 == w { self.typed.1.as_str() } else { "" };
        let mut lines = vec![format!("{typed}{more}")];
        // 위쪽 화살표로 부른 명령이나 사용자가 쳐 둔 것은 화면에만 있다
        let term = win::is_terminal(w);
        if term { sleep(60); }
        for t in if term { self.uia()?.read(w).unwrap_or_default() } else { vec![] }.into_iter().filter_map(|e| e.screen) {
            let Some(last) = t.last() else { continue };
            lines.push(format!("{last}{more}"));
            // 긴 명령은 다음 줄로 넘어간다
            if let [.., up, _] = t.as_slice() && up.chars().count() >= 60 { lines.push(format!("{up}{last}{more}")); }
            if last.trim_start().to_lowercase().starts_with("diskpart>") { lines.push(format!("DISKPART> {typed}{more}")); }
        }
        match lines.iter().flat_map(|l| l.lines()).find_map(wipes_disk) {
            Some(c) => self.ask(&format!("디스크 포맷: {}", squeeze(&c, 200)), w),
            None => Ok(()),
        }
    }

    /// 줄바꿈이 든 글을 넣기 전에.
    pub(super) fn gate_lines(&mut self, w: Hwnd, text: &str, to: &Told) -> R<()> {
        self.gate(to, w)?;
        if text.contains('\n') && self.pol.asks_key(&exe(w), "enter") { self.ask("줄바꿈이 든 글 입력 (Enter로 발송될 수 있음)", w)?; }
        if text.contains(['\n', '\r']) { self.gate_command(w, text)?; }
        Ok(())
    }

    /// 키를 누르기 전에. `to`는 그 키를 받을 것.
    pub(super) fn gate_key(&mut self, w: Hwnd, combo: &str, to: &Told) -> R<()> {
        let c = combo.to_lowercase().replace(' ', "");
        let enter = is_enter(&c);
        // 포맷 창에서는 Enter나 Alt+S로도 시작된다
        if (enter || c.starts_with("alt+") && c != "alt+f4") && self.format_window(w, "") { return self.ask(&format!("디스크 포맷: {}", win::title(w)), w); }
        match hits(&self.pol, &exe(w), &c) {
            Hits::Listed => self.ask(&format!("{combo} · {}", to.names.first().map_or("", |n| n)), w)?,
            Hits::Focused => self.gate(to, w)?,
            Hits::Lettered(mark) => {
                let names = self.read(w).unwrap_or_default().into_iter().map(|(_, e)| e).filter(|e| e.acts && e.name.to_lowercase().contains(&mark)).map(|e| e.name).collect();
                self.gate(&Told { names, button: true }, w)?;
            }
            Hits::Nothing => {}
        }
        if enter { self.gate_command(w, "")?; }
        Ok(())
    }

    fn format_window(&self, w: Hwnd, name: &str) -> bool {
        self.pol.ask_format && formats(&win::title(w), name, || self.uia().and_then(|u| u.read(w)).unwrap_or_default().iter().map(|e| (e.kind_name(), e.name.clone())).collect())
    }

    pub(super) fn hold(&mut self, need: Consent, steps: &[Step]) -> String {
        let mut shown: Vec<String> = need.facts.iter().take(FACTS).cloned().collect();
        if need.facts.len() > FACTS { shown.push(format!("그 밖에 {}줄", need.facts.len() - FACTS)); }
        let until = if self.pol.approve_minutes == 0 { 0 } else { now_ms() + self.pol.approve_minutes * 60_000 };
        let card = Card::new(self.lane, &need.what, &need.place, &shown, until);
        let code = &card.code;
        let mut text = format!("승인 필요 [{code}]\n  {}\n  {}", need.what, need.place);
        for f in &shown { text += &format!("\n  - {f}"); }
        if Phone::load(&self.phone).is_some() {
            text += &format!("\n  폰 앱에 요청을 보냄{}. 결과: wait {code}", if self.desk.phone_near() { "" } else { " (지금은 폰이 연결돼 있지 않음)" });
        }
        text += &format!("\n  사용자가 대화에서 승인하면: approve {code} \"사용자가 한 말\"");
        self.desk.open(card.clone());
        self.pending = Some(Pending { card, need, steps: steps.to_vec(), who: self.who.clone() });
        text
    }

    pub(super) fn drop_pending(&mut self, end: &str, why: &str) {
        if let Some(p) = self.pending.take() && let Some(c) = self.desk.take(&p.card.code) {
            self.desk.done(c, end, false, why.into());
        }
    }

    /// 번호는 한 번만 쓸 수 있다. 틀리거나 지난 번호면 아무것도 실행하지 않는다.
    fn claim(&mut self, code: &str) -> R<Pending> {
        if self.pending.as_ref().is_none_or(|p| p.card.code != code) {
            return Err("그 번호로 기다리는 동작이 없음. 다른 조작을 했거나 이미 쓴 번호".into());
        }
        let p = self.pending.take().ok_or("기다리는 동작이 없음")?;
        self.desk.take(code).ok_or("승인 번호가 만료됨. 다시 요청하세요")?;
        Ok(p)
    }

    pub(super) fn approve(&mut self, code: &str, note: &str) -> R<Pending> {
        if note.trim().is_empty() { return Err("사용자가 한 말을 함께 적으세요".into()); }
        let p = self.claim(code)?;
        self.record("approve", &Ok(format!("{} | {} | 사용자: {}", p.need.what, p.need.place, squeeze(note, 200))));
        Ok(p)
    }

    /// 서명이 틀리면 요청을 그대로 둔다. 남이 틀린 서명을 보내 요청을 없앨 수 없게.
    pub(super) fn sign(&mut self, code: &str, sig: &str) -> R<Pending> {
        let phone = Phone::load(&self.phone).ok_or("등록된 폰이 없음")?;
        let p = self.pending.as_ref().filter(|p| p.card.code == code).ok_or("이미 끝난 요청")?;
        if !phone.signed(&p.card.body, sig) {
            self.record("sign", &Err("서명이 맞지 않음".into()));
            return Err("서명이 맞지 않음".into());
        }
        let p = self.claim(code)?;
        self.record("sign", &Ok(format!("{} | {} | 폰: {}", p.need.what, p.need.place, phone.name)));
        Ok(p)
    }

    /// 일정이 시작해도 되는지 물은 것의 답. 하는 것은 시계라 여기서는 답만 전한다.
    pub(super) fn answer(&mut self, req: &Request) -> R<String> {
        let (code, verb, by) = match req {
            Request::Approve { code, note } if note.trim().is_empty() => return Err(format!("사용자가 한 말을 함께 적으세요: {code}")),
            Request::Approve { code, note } => (code, "approve", format!("사용자: {}", squeeze(note, 200))),
            Request::Sign { code, sig } => {
                let phone = Phone::load(&self.phone).ok_or("등록된 폰이 없음")?;
                let body = self.desk.body(code).ok_or("이미 끝난 요청")?;
                if !phone.signed(&body, sig) {
                    self.record("sign", &Err("서명이 맞지 않음".into()));
                    return Err("서명이 맞지 않음".into());
                }
                (code, "sign", format!("폰: {}", phone.name))
            }
            Request::Deny { code } => (code, "deny", String::new()),
            _ => return Err("승인이 아님".into()),
        };
        let yes = verb != "deny";
        let card = self.desk.answer(code, yes).ok_or("이미 끝난 요청")?;
        self.record(verb, &Ok(format!("{} | {} | {by}", card.what, card.place)));
        Ok(if yes { "시작함" } else { "거절함" }.into())
    }

    pub(super) fn go(&mut self, p: Pending) -> Response {
        self.enter(&p.who);
        if self.lane == Lane::Pc && self.pol.ask_window {
            // PC의 승인 창이 버튼을 가리고 있을 수 있다. 닫히고 손이 마우스에서 떨어질 틈을 준다
            for _ in 0..40 {
                if !crate::notice::asking(&p.card.code) { break; }
                sleep(25);
            }
            sleep(300);
        }
        self.granted = Some(p.need);
        self.doing = Some(p.card.clone());
        let r = self.run(&p.steps, 0, true, false);
        self.doing = None;
        let end = if r.ok { "승인" } else if self.pending.is_some() { "다시 확인" } else { "실패" };
        self.desk.done(p.card, end, r.ok, r.text.clone());
        r
    }

    /// 메뉴처럼 제목 없는 창은 그것을 띄운 창.
    pub(super) fn main_of(&self, w: Hwnd) -> Hwnd {
        let named = |w: &Hwnd| !win::title(*w).is_empty();
        if named(&w) { w } else { win::owners(w).into_iter().find(named).or(self.me.cur).unwrap_or(w) }
    }

    pub(super) fn ask(&mut self, what: &str, w: Hwnd) -> R<()> {
        // 금액과 받는 사람은 누를 그 창에서 읽는다. 다른 창의 것을 보여 주면 안 된다
        let w = self.main_of(w);
        let v = self.view(w, false).unwrap_or(View { els: vec![], pics: None });
        let photo = !v.items().is_empty();
        let mut lines: Vec<String> = v.els.iter().filter(|(_, e)| e.useful(false) && !e.password)
            .filter_map(|(_, e)| told(e.kind_name() == "button", &e.name, e.value.as_deref().unwrap_or(""))).collect();
        lines.extend(v.items().iter().map(|(_, e)| squeeze(&photo::mended(e), 120)).filter(|l| !l.is_empty()));
        let place = format!("{} · {}{}", exe(w).trim_end_matches(".exe"), win::title(w), if photo { " (사진에서 읽음)" } else { "" });
        self.consent(Consent { what: what.into(), place, facts: facts(&lines) })
    }

    pub(super) fn consent(&mut self, need: Consent) -> R<()> {
        // 승인받은 뒤 버튼·창·금액·받는 사람이 달라졌으면 다시 묻는다
        if self.granted.take().is_some_and(|g| g == need) { return Ok(()); }
        self.wanted = Some(need);
        Err("승인 필요".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(button: bool, names: &[&str]) -> Told { Told { names: names.iter().map(|s| s.to_string()).collect(), button } }

    /// 단추 안의 글이나 그림을 눌러도 감싼 단추의 이름이 함께 온다 (uia::told).
    #[test]
    fn every_name_of_a_button_counts() {
        let f = |button, names: &[&str]| asks(&Policy::default(), &seen(button, names));
        assert_eq!(f(true, &["5,890원", "결제하기"]), Ok(Some("결제하기".into())));
        assert_eq!(f(true, &["그림", "5,890원 결제하기", "5,890원"]), Ok(Some("5,890원 결제하기".into())));
        assert_eq!(f(false, &["송금하기(_Q)"]), Ok(Some("송금하기(_Q)".into())));
        assert_eq!(f(true, &["닫기", "확인"]), Ok(None));
        assert_eq!(f(true, &[]), Ok(None));
        assert!(f(true, &["결제하기", "현금매수"]).is_err(), "매매는 승인도 받지 않음");
        // 긴 단추는 묻고, 같은 길이의 목록 줄은 안 묻는다
        let long = "김시험 님에게 이번 달 회비 50,000원 송금하기";
        assert_eq!((f(true, &[long]), f(false, &[long])), (Ok(Some(long.into())), Ok(None)));
    }

    #[test]
    fn keys_reach_the_same_question() {
        let p = Policy::default();
        for c in ["enter", "shift+enter", "ctrl+return", "space", "shift+space"] { assert_eq!(hits(&p, "shop.exe", c), Hits::Focused, "{c}"); }
        assert_eq!(hits(&p, "shop.exe", "alt+q"), Hits::Lettered("(q)".into()));
        for c in ["a", "tab", "alt+f4", "alt+tab", "ctrl+c", "esc"] { assert_eq!(hits(&p, "shop.exe", c), Hits::Nothing, "{c}"); }
        let p = Policy { ask_keys: vec!["shop:enter".into()], ..Policy::default() };
        assert_eq!((hits(&p, "shop.exe", "enter"), hits(&p, "memo.exe", "enter")), (Hits::Listed, Hits::Focused));
    }

    #[test]
    fn format_windows() {
        let w = |title: &str, name: &str, els: &[(&'static str, &str)]| formats(title, name, || els.iter().map(|(k, n)| (*k, n.to_string())).collect());
        let (fs, stop) = (("combo", "파일 시스템"), ("button", "취소"));
        assert!(w("포맷 로컬 디스크 (Q:)", "", &[fs, ("button", "시작(S)")]));
        assert!(w("Format USB Drive (E:)", "Start", &[fs]));
        assert!(w("설정", "포맷", &[fs, stop]));
        assert!(!w("설정", "포맷", &[fs]), "취소가 없으면 확인 창이 아님");
        assert!(!w("포맷 로컬 디스크 (Q:)", "확인", &[("text", "포맷을 완료했습니다."), ("button", "확인")]), "끝났다는 알림");
        assert!(!w("서식", "시작", &[fs, stop]));
    }

    #[test]
    fn keys_that_press() {
        for c in ["enter", "shift+enter", "ctrl+return", "shift+space"] { assert!(super::presses(c), "{c}"); }
        for c in ["a", "ctrl+a", "tab", "alt+f4", "esc"] { assert!(!super::presses(c), "{c}"); }
    }

    #[test]
    fn money_lines() {
        for l in ["text \"합계 12,000원\"", "₩9,900", "total $5"] { assert!(super::is_money(l), "{l}"); }
        for l in ["회원가입", "3개", "원하는 상품"] { assert!(!super::is_money(l), "{l}"); }
    }

    #[test]
    fn facts_for_consent() {
        let v = |l: &[&str]| super::facts(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            v(&["배송 1건 중 1", "멀티탭 3m, 1개", "수량 1개 / 무료배송", "결제수단", "총 상품 가격", "24,900원", "쿠폰할인", "-500원", "배송비", "0원", "총 결제 금액", "24,400원"]),
            ["상품: 멀티탭 3m, 1개 (수량 1개 / 무료배송)", "총 결제 금액: 24,400원", "총 상품 가격: 24,900원", "쿠폰할인: -500원", "배송비: 0원"],
        );
        assert_eq!(v(&["홈", "받는 분", "김철수", "이체금액", "50,000원", "수수료", "면제", "확인"]), ["받는 분: 김철수", "이체금액: 50,000원", "수수료: 면제"]);
        assert_eq!(v(&["예금주: 김철수", "합계 9,900원", "합계 9,900원"]), ["예금주: 김철수", "합계 9,900원"]);
        assert_eq!(v(&["총 결제금액", "84,300 원", "9,900원", "쿠폰 3장", "1,000원"]), ["총 결제금액: 84,300 원", "9,900원", "1,000원"]);
        assert!(v(&["홈", "검색", "3개"]).is_empty());
    }
}

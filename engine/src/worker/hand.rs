//! 사용자에게 넘기기. 요청을 만들고 폰의 서명을 확인하는 일까지만 하고, 화면과 입력은 crate::hand가 맡는다.
use super::*;
use crate::hand::{Aim, Offer, pair};

impl Worker {
    pub(super) fn hand_offer(&mut self, target: Option<&str>, what: &str, mine: bool) -> R<String> {
        if Phone::load(&self.phone).is_none() { return Err("등록된 폰이 없음. 사용자가 PC에서 직접 해야 함".into()); }
        let (aim, place) = match target {
            None if self.hand.busy() => (Aim::Same, "이어서".to_string()),
            // 크롬이 꺼져 있으면 폰에서 고른다. 맨 앞에 있는 창을 마음대로 열지 않는다
            None => (self.hand.seen_tab().unwrap_or(Aim::Pick), "PC 화면".into()),
            Some(t) if is_phone(t) => return Err("폰에서 할 일은 넘길 것 없이 사용자가 폰에서 바로 하면 됨. 말로 부탁하고 끝났다고 하면 이어서 하세요".into()),
            Some(t) => match self.tab_spec(t)? {
                Some(n) => {
                    let v = self.chrome("tabs", serde_json::json!({}))?;
                    let id = self.id(n)?;
                    let tab = v.as_array().into_iter().flatten().find(|t| t["id"].as_i64() == Some(id)).map(|t| self.tab(t)).ok_or("탭이 닫혔음")?;
                    (Aim::Tab(id), format!("chrome · {} · {}", squeeze(&tab.title, 60), tab.host))
                }
                None => { let w = self.window(t)?; (Aim::Win(w), format!("{} · {}", exe(w).trim_end_matches(".exe"), squeeze(&win::title(w), 60))) }
            },
        };
        let what = if mine { "PC 화면".to_string() } else { squeeze(what, 80) };
        if what.is_empty() { return Err("사용자가 무엇을 하면 되는지 적으세요".into()); }
        let (code, (secret, key)) = (new_code(), pair());
        let body = serde_json::json!({ "kind": "hand", "code": code, "nonce": random_hex(16), "what": what, "place": place, "facts": [], "until": 0, "key": key }).to_string();
        let card = Card { lane: Lane::Pc, code: code.clone(), what: what.clone(), place: place.clone(), body: body.clone(), until: 0 };
        self.hand.offer(Offer { card: card.clone(), secret, aim });
        if mine { return Ok(serde_json::json!({ "code": code, "body": body }).to_string()); }
        self.desk.offer(card);
        self.record("hand", &Ok(format!("{what} | {place}")));
        Ok(format!("사용자에게 넘김 [{code}]\n  {what}\n  {place}\n  폰에 알림을 보냄{}. 결과: wait {code}\n  사용자가 PC에서 직접 하고 대화로 알려 주면: approve {code} \"사용자가 한 말\"",
            if self.desk.phone_near() { "" } else { " (지금은 폰이 연결돼 있지 않음)" }))
    }

    /// 폰이 이번에 만든 열쇠까지 서명해야 한다. 중계가 자기 열쇠로 바꿔 넣을 수 없다.
    pub(super) fn hand_open(&mut self, code: &str, key: &str, sig: &str, size: (f64, f64)) -> R<String> {
        let phone = Phone::load(&self.phone).ok_or("등록된 폰이 없음")?;
        let body = self.hand.body(code).ok_or("이미 끝난 요청")?;
        if !phone.signed_as("pc-hand", &format!("{body}\n{key}"), sig) {
            self.record("hand_open", &Err("서명이 맞지 않음".into()));
            return Err("서명이 맞지 않음".into());
        }
        let o = self.hand.take(code).ok_or("이미 끝난 요청")?;
        let place = o.card.place.clone();
        let r = self.hand.open(o, key, size).map(|_| "열림".to_string());
        if let Err(e) = &r { self.desk.withdraw(code, "실패", false, e.clone()); }
        self.record("hand_open", &r.clone().map(|_| format!("{place} | 폰: {}", phone.name)));
        r
    }
}

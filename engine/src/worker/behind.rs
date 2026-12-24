//! 창을 앞에 두지 않고 하기. 사용자가 PC를 쓰는 동안에도 방해하지 않는 것이 기본이다.
//! 뒤에서 못 하는 단계만 앞자리를 잠깐 빌리고, 끝나면 쓰던 창과 마우스를 돌려놓는다.
use super::*;
use crate::notice;

/// 이만큼 손을 대지 않았으면 자리를 비운 것으로 본다
const AWAY: Duration = Duration::from_secs(300);
/// 앞으로 나서기 전에 기다리는, 손이 멎은 시간. 치던 글이 다른 창으로 가지 않게 한다
const STILL: Duration = Duration::from_millis(1200);
/// 쓰는 중이면 이만큼까지 기다린다
const PATIENCE: Duration = Duration::from_secs(20);
/// 칸에 바로 보낼 수 있는 키. 함께 누르는 키가 있으면 앞에서 해야 한다
const KEYS: [&str; 14] = ["enter", "return", "backspace", "delete", "del", "home", "end", "up", "down", "left", "right", "pageup", "pagedown", "esc"];

/// 앞자리를 빌린 동안 기억해 둘 것.
pub(super) struct Front {
    /// 사용자가 쓰던 창과 마우스 자리
    user: Hwnd,
    mouse: (i32, i32),
    /// 앞에 둔 채로 끝낸다 (창을 앞으로 가져오는 것 자체가 시킨 일)
    pub stay: bool,
    /// 앞에 온 크롬 창에서 원래 보이던 탭
    pub tab: Option<i64>,
    /// 그동안 승인 창이 뜨거나 가리지 않게 한다
    _stage: notice::Stage,
}

/// 칸에 글을 넣는 길. 창 번호가 있는 칸은 친 것처럼 한 자씩, 아니면 값을 통째로.
enum Way { Native(Hwnd, bool), Value }

impl Worker {
    fn quiet(&self, s: &Step) -> bool { self.pol.background && !s.mouse }

    /// 사용자가 지금 PC를 쓰고 있는지.
    pub(super) fn in_use(&self) -> bool { input::user_idle() < AWAY || win::fullscreen() }

    /// 진짜 마우스나 키보드를 쓰기 전에 부른다. 이미 빌렸으면 그새 사용자가 마우스를 움직였는지만 본다.
    pub(super) fn take_front(&mut self) -> R<()> {
        // 진짜로 누르고 나면 뒤에서 고른 칸은 더 이상 맞지 않는다
        self.me.aim = None;
        if self.front.is_some() { return self.unmoved(); }
        if self.pol.background && self.in_use() {
            notice::show(true);
            let t = Instant::now();
            while input::user_idle() < STILL {
                if let Err(e) = halted() { notice::show(false); return Err(e); }
                if t.elapsed() > PATIENCE { notice::show(false); return Err("뒤에서 할 수 없는 단계인데 사용자가 PC를 계속 쓰는 중. 잠시 뒤 다시 하세요".into()); }
                sleep(50);
            }
        }
        let stage = notice::stage();
        self.cursor = input::cursor();
        self.front = Some(Front { user: win::foreground(), mouse: self.cursor, stay: false, tab: None, _stage: stage });
        Ok(())
    }

    /// 하다가 잘못됐을 때. 빌린 자리를 놓기만 한다.
    pub(super) fn leave_front(&mut self) {
        notice::show(false);
        self.front = None;
    }

    /// 한 묶음이 끝났을 때. `user`와 `busy`는 시작할 때 앞에 있던 창과, 사용자가 쓰고 있었는지.
    pub(super) fn give_back(&mut self, user: Hwnd, busy: bool, before: &HashSet<Hwnd>) {
        notice::show(false);
        let front = self.front.take();
        if !self.pol.background || !busy { return; }
        let now = win::foreground();
        let Some(f) = front else {
            // 뒤에서 했는데 앱이나 새로 뜬 창이 스스로 앞에 나왔다
            let ours = !before.contains(&now) || self.me.cur.is_some_and(|w| win::pid_of(w) == win::pid_of(now));
            if now != user && now != 0 && ours && win::usable(user) { let _ = win::activate(user); }
            return;
        };
        // 펼쳐 둔 메뉴는 앞에서 물러나면 닫힌다. 다음에 그 메뉴를 누르려는 것이다
        if f.stay || self.me.cur.is_some_and(|w| w != f.user && !win::popups(w).is_empty()) { return; }
        if let Some(t) = f.tab { let _ = self.chrome("show", serde_json::json!({ "tab": t })); }
        if now != f.user && win::usable(f.user) { let _ = win::activate(f.user); }
        if input::cursor() == self.cursor { let _ = input::move_to(f.mouse.0, f.mouse.1); }
    }

    fn way(&self, e: &El) -> Option<Way> {
        if !matches!(e.kind_name(), "edit" | "doc") || !e.enabled || e.screen.is_some() { return None; }
        if let Some((w, multi)) = e.native().and_then(win::edit_box) { return Some(Way::Native(w, multi)); }
        // 문서에 값을 통째로 넣으면 서식이 사라진다
        (e.kind_name() == "edit" && e.can_set()).then_some(Way::Value)
    }

    /// 글 칸을 누르는 것은 다음에 칠 곳을 정하는 일이다. 뒤에서 칠 수 있는 칸이면 기억만 해 둔다.
    pub(super) fn aim_at(&mut self, s: &Step, e: &El) -> bool {
        let ok = self.quiet(s) && !e.password && self.way(e).is_some();
        self.me.aim = ok.then(|| e.clone());
        ok
    }

    fn aimed(&self, s: &Step) -> Option<El> {
        let w = match &s.r#in { Some(x) => self.window(x).ok()?, None => self.me.cur? };
        self.me.aim.clone().filter(|a| a.hwnd == w && win::usable(w))
    }

    /// 뒤에서 할 수 없으면 None. 그때까지 칸에는 아무것도 들어가지 않는다.
    pub(super) fn type_behind(&mut self, s: &Step, into: Option<&El>, text: &str) -> Option<R<String>> {
        if !self.quiet(s) { return None; }
        let e = match into { Some(e) => e.clone(), None => self.aimed(s)? };
        let way = self.way(&e)?;
        let lines = text.contains(['\n', '\r']);
        if lines && !matches!(way, Way::Native(_, true)) { return None; }
        self.target(e.hwnd);
        if lines && let Err(x) = self.gate_lines(e.hwnd, text, &Told { names: vec![e.name.clone()], button: false }) { return Some(Err(x)); }
        let read = || match way { Way::Native(w, _) => Some(win::text_of(w)), Way::Value => e.value_now() };
        let was = read()?;
        let sent = match way {
            Way::Native(w, _) => text.encode_utf16().filter(|c| *c != b'\r' as u16).enumerate().try_for_each(|(i, c)| {
                if i % 16 == 0 { halted()?; }
                win::send_char(w, if c == b'\n' as u16 { b'\r' as u16 } else { c })
            }),
            Way::Value => e.set(&format!("{was}{text}")),
        };
        let t = Instant::now();
        let mut now = read().unwrap_or_default();
        while now == was && !text.is_empty() && t.elapsed() < Duration::from_millis(300) { sleep(20); now = read().unwrap_or_default(); }
        if now == was && !text.is_empty() { return None; }
        if let Err(x) = sent.and_then(|_| check_typed(text, &now)) { return Some(Err(x)); }
        if self.typed.0 != e.hwnd { self.typed = (e.hwnd, String::new()); }
        self.typed.1.push_str(text.rsplit(['\n', '\r']).next().unwrap_or(""));
        self.me.aim = Some(e);
        Some(Ok(format!("{}자 입력 (뒤에서)", text.chars().count())))
    }

    pub(super) fn key_behind(&mut self, s: &Step, combo: &str, keys: &[u16]) -> Option<R<String>> {
        if !self.quiet(s) || !KEYS.contains(&combo.to_lowercase().as_str()) { return None; }
        let e = self.aimed(s)?;
        let Way::Native(to, _) = self.way(&e)? else { return None };
        if let Err(x) = self.gate_key(e.hwnd, combo, &Told { names: vec![e.name.clone()], button: false }) { return Some(Err(x)); }
        if matches!(combo.to_lowercase().as_str(), "enter" | "return" | "esc") { self.typed.1.clear(); }
        Some(win::send_key(to, keys[0]).map(|_| format!("{combo} (뒤에서)")))
    }

    pub(super) fn scroll_behind(&mut self, s: &Step, spot: &Spot, n: i32) -> Option<R<String>> {
        if !self.quiet(s) { return None; }
        let e = match spot { Spot::El(e) => (**e).clone(), Spot::At(w, x, y) => self.under(*w, *x, *y)?, Spot::Pic(..) => return None };
        let at = self.uia().ok()?.scroll(&e, n)?;
        self.target(e.hwnd);
        Some(Ok(format!("{n}칸, 위치 {at:.0}%")))
    }
}

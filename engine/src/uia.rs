//! Windows UI Automation으로 창의 요소를 읽고 누른다.
use crate::policy::is_secret;
use crate::win::{Hwnd, h};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::SafeArrayDestroy;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Interface};

const MAX_NODES: usize = 6000;

pub struct Uia {
    auto: IUIAutomation,
    /// 창 전체를 한 번에
    cache: IUIAutomationCacheRequest,
    /// 요소 하나씩
    single: IUIAutomationCacheRequest,
    walker: IUIAutomationTreeWalker,
    /// 한 번에 읽기가 실패한 창. 잠시 하나씩 읽는다
    rough: RefCell<HashMap<Hwnd, Instant>>,
}

#[derive(Clone)]
pub struct El {
    pub el: IUIAutomationElement,
    pub hwnd: Hwnd,
    pub rid: Vec<i32>,
    pub kind: UIA_CONTROLTYPE_ID,
    pub name: String,
    pub value: Option<String>,
    pub rect: RECT,
    pub enabled: bool,
    pub offscreen: bool,
    pub password: bool,
    pub focused: bool,
    pub acts: bool,
    pub toggle: Option<i32>,
    pub selected: bool,
    pub expanded: Option<i32>,
    pub depth: usize,
    pub parent_name: String,
    /// 터미널 화면에 보이는 줄
    pub screen: Option<Vec<String>>,
}

/// 누르면 눌리는 것의 이름들. 첫째가 보여 줄 이름이고, 승인 판단은 전부 본다.
#[derive(Clone, Default)]
pub struct Told { pub names: Vec<String>, pub button: bool }

/// 키보드를 받을 것.
pub struct Focused { pub name: String, pub password: bool, pub told: Told }

fn is_button(kind: &str) -> bool { matches!(kind, "button" | "link" | "menu" | "check" | "radio" | "tab") }

/// 숫자를 뺀 이름. 남은 시간이나 개수가 바뀐 것은 같은 것으로 본다.
fn steady(name: &str) -> String { name.chars().filter(|c| !c.is_ascii_digit()).collect() }

fn msg(e: windows::core::Error) -> String {
    match e.code().0 as u32 {
        GONE => "요소가 사라짐. look을 다시 하세요".into(),
        0x80131505 => "앱이 응답하지 않음".into(),
        0x80040200 => "비활성 상태라 누를 수 없음".into(),
        c => format!("{} (0x{c:08X})", e.message().trim()),
    }
}

const GONE: u32 = 0x80040201;

/// 창을 띄우는 버튼은 누른 뒤 응답이 늦을 수 있다. 눌린 것으로 본다.
fn timed_out(e: &windows::core::Error) -> bool {
    e.code().0 as u32 == 0x80131505
}

/// 이름. 그림만 있는 단추처럼 이름이 없으면 마우스를 올렸을 때 뜨는 설명을 쓴다.
fn called(name: String, help: impl FnOnce() -> String, kind: UIA_CONTROLTYPE_ID) -> String {
    let own = squeeze(&name, 120);
    let control = [UIA_ButtonControlTypeId, UIA_SplitButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_RadioButtonControlTypeId, UIA_EditControlTypeId, UIA_ComboBoxControlTypeId, UIA_SliderControlTypeId, UIA_MenuItemControlTypeId, UIA_TabItemControlTypeId, UIA_HyperlinkControlTypeId];
    if own.is_empty() && control.contains(&kind) { squeeze(&help(), 80) } else { own }
}

impl Uia {
    pub fn new() -> Result<Uia, String> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(msg)?;
            let auto: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).map_err(msg)?;
            if let Ok(a) = auto.cast::<IUIAutomation2>() {
                let _ = a.SetConnectionTimeout(3000);
                let _ = a.SetTransactionTimeout(5000);
            }
            let request = |scope| {
                let c = auto.CreateCacheRequest()?;
                for p in [
                    UIA_RuntimeIdPropertyId, UIA_ControlTypePropertyId, UIA_NamePropertyId, UIA_BoundingRectanglePropertyId,
                    UIA_IsEnabledPropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId, UIA_HasKeyboardFocusPropertyId,
                    UIA_IsInvokePatternAvailablePropertyId, UIA_IsValuePatternAvailablePropertyId, UIA_IsTogglePatternAvailablePropertyId,
                    UIA_IsSelectionItemPatternAvailablePropertyId, UIA_IsExpandCollapsePatternAvailablePropertyId,
                    UIA_ValueValuePropertyId, UIA_ToggleToggleStatePropertyId, UIA_SelectionItemIsSelectedPropertyId,
                    UIA_ExpandCollapseExpandCollapseStatePropertyId, UIA_ClassNamePropertyId, UIA_AutomationIdPropertyId,
                    UIA_HelpTextPropertyId,
                ] {
                    c.AddProperty(p)?;
                }
                c.SetTreeScope(scope)?;
                c.SetTreeFilter(&auto.ControlViewCondition()?)?;
                Ok::<_, windows::core::Error>(c)
            };
            let (cache, single) = (request(TreeScope_Subtree).map_err(msg)?, request(TreeScope_Element).map_err(msg)?);
            let walker = auto.ControlViewWalker().map_err(msg)?;
            Ok(Uia { auto, cache, single, walker, rough: RefCell::default() })
        }
    }

    /// 창 하나의 요소 전부. 보통 프로세스 사이 왕복은 한 번이다.
    pub fn read(&self, hwnd: Hwnd) -> Result<Vec<El>, String> {
        if self.rough.borrow().get(&hwnd).is_none_or(|t| t.elapsed() > Duration::from_secs(4)) {
            match unsafe { self.auto.ElementFromHandleBuildCache(h(hwnd), &self.cache) } {
                Ok(root) => {
                    let mut out = vec![];
                    self.walk(&root, hwnd, 0, "", &mut out);
                    return Ok(out);
                }
                Err(_) => { self.rough.borrow_mut().insert(hwnd, Instant::now()); }
            }
        }
        self.step_through(hwnd)
    }

    /// 앱이 깨진 트리를 줄 때. 요소마다 왕복하므로 느리다. 순환은 번호로 끊는다.
    fn step_through(&self, hwnd: Hwnd) -> Result<Vec<El>, String> {
        let end = Instant::now() + Duration::from_secs(3);
        let root = unsafe { self.auto.ElementFromHandleBuildCache(h(hwnd), &self.single) }.map_err(msg)?;
        let (mut out, mut met) = (vec![], HashSet::new());
        let mut stack = vec![(root, 0, String::new())];
        while let Some((e, depth, parent)) = stack.pop() {
            if out.len() >= MAX_NODES || Instant::now() > end { break; }
            let node = self.node(&e, hwnd, depth, &parent);
            if depth > 60 || (!node.rid.is_empty() && !met.insert(node.rid.clone())) { continue; }
            // 형제를 먼저 쌓아야 자식부터 꺼내져 화면 순서가 유지된다
            if depth > 0 && let Ok(next) = unsafe { self.walker.GetNextSiblingElementBuildCache(&e, &self.single) } {
                stack.push((next, depth, parent));
            }
            if let Ok(kid) = unsafe { self.walker.GetFirstChildElementBuildCache(&e, &self.single) } {
                stack.push((kid, depth + 1, node.name.clone()));
            }
            out.push(node);
        }
        Ok(out)
    }

    fn walk(&self, e: &IUIAutomationElement, hwnd: Hwnd, depth: usize, parent: &str, out: &mut Vec<El>) {
        if out.len() >= MAX_NODES || depth > 80 { return; }
        let node = self.node(e, hwnd, depth, parent);
        let name = node.name.clone();
        out.push(node);
        unsafe {
            // 자식이 없으면 null이 와서 Err가 된다
            let Ok(kids) = e.GetCachedChildren() else { return };
            for i in 0..kids.Length().unwrap_or(0) {
                if let Ok(k) = kids.GetElement(i) { self.walk(&k, hwnd, depth + 1, &name, out); }
            }
        }
    }

    fn node(&self, e: &IUIAutomationElement, hwnd: Hwnd, depth: usize, parent: &str) -> El {
        unsafe {
            let flag = |p| e.GetCachedPropertyValue(p).ok().and_then(|v| bool::try_from(&v).ok()).unwrap_or(false);
            let num = |p| e.GetCachedPropertyValue(p).ok().and_then(|v| i32::try_from(&v).ok());
            let has_value = flag(UIA_IsValuePatternAvailablePropertyId);
            let sel = flag(UIA_IsSelectionItemPatternAvailablePropertyId);
            let tog = flag(UIA_IsTogglePatternAvailablePropertyId);
            let exp = flag(UIA_IsExpandCollapsePatternAvailablePropertyId);
            let word = |b: windows::core::Result<BSTR>| b.map(|b| b.display().to_string()).unwrap_or_default();
            // Windows Terminal과 예전 콘솔 창
            let term = word(e.CachedClassName()) == "TermControl" || word(e.CachedAutomationId()) == "Text Area";
            let offscreen = e.CachedIsOffscreen().is_ok_and(|b| b.as_bool());
            let kind = e.CachedControlType().unwrap_or_default();
            let name = called(word(e.CachedName()), || word(e.CachedHelpText()), kind);
            // 카드번호나 인증번호는 비밀번호 칸으로 표시하지 않는 앱이 많다
            let password = e.CachedIsPassword().is_ok_and(|b| b.as_bool())
                || kind == UIA_EditControlTypeId && !term && is_secret(&format!("{name} {}", word(e.CachedAutomationId()).replace('_', " ")));
            El {
                el: e.clone(),
                hwnd,
                rid: self.runtime_id(e),
                kind,
                name,
                value: (has_value && !password)
                    .then(|| e.GetCachedPropertyValue(UIA_ValueValuePropertyId).ok())
                    .flatten()
                    .and_then(|v| BSTR::try_from(&v).ok())
                    .map(|b| squeeze(&b.display().to_string(), 120)),
                rect: e.CachedBoundingRectangle().unwrap_or_default(),
                enabled: e.CachedIsEnabled().is_ok_and(|b| b.as_bool()),
                offscreen,
                password,
                focused: e.CachedHasKeyboardFocus().is_ok_and(|b| b.as_bool()),
                acts: sel || tog || exp || flag(UIA_IsInvokePatternAvailablePropertyId),
                toggle: tog.then(|| num(UIA_ToggleToggleStatePropertyId)).flatten(),
                selected: sel && flag(UIA_SelectionItemIsSelectedPropertyId),
                expanded: exp.then(|| num(UIA_ExpandCollapseExpandCollapseStatePropertyId)).flatten(),
                depth,
                parent_name: parent.to_string(),
                screen: (term && !offscreen).then(|| term_lines(e, false)).flatten(),
            }
        }
    }

    fn runtime_id(&self, e: &IUIAutomationElement) -> Vec<i32> {
        unsafe {
            let Ok(sa) = e.GetRuntimeId() else { return vec![] };
            if sa.is_null() { return vec![]; }
            let mut p = std::ptr::null_mut();
            let v = match self.auto.IntSafeArrayToNativeArray(sa, &mut p) {
                Ok(n) if !p.is_null() => {
                    let v = std::slice::from_raw_parts(p, n as usize).to_vec();
                    CoTaskMemFree(Some(p as *const _));
                    v
                }
                _ => vec![],
            };
            let _ = SafeArrayDestroy(sa);
            v
        }
    }

    /// 지금 키보드를 받을 것.
    pub fn focused(&self, hwnd: Hwnd) -> Option<Focused> {
        let e = unsafe { self.auto.GetFocusedElementBuildCache(&self.single) }.ok()?;
        let e = self.node(&e, hwnd, 1, "");
        // 글 칸은 이름만 본다. 거기서 Enter를 치면 이름대로 될 수 있다
        let told = if matches!(e.kind_name(), "edit" | "doc") { None } else { self.told(&e).ok() };
        Some(Focused { told: told.unwrap_or_else(|| Told { names: vec![e.name.clone()], button: false }), name: e.name, password: e.password })
    }

    /// 누르기 직전에 다시 읽은 이름들: 자신, 안에 든 글, 감싼 단추. 본 뒤에 다른 것으로 바뀌었으면 누르지 않게 한다.
    pub fn told(&self, e: &El) -> Result<Told, String> {
        let kind = e.kind_name();
        // 글 칸을 누르는 것은 고르는 일일 뿐이다
        if matches!(kind, "edit" | "doc") { return Ok(Told::default()); }
        let word = |b: windows::core::Result<BSTR>| b.map(|b| b.display().to_string()).unwrap_or_default();
        let name = match unsafe { e.el.CurrentName() } {
            Ok(n) => called(n.display().to_string(), || word(unsafe { e.el.CurrentHelpText() }), e.kind),
            Err(x) if x.code().0 as u32 == GONE => return Err(msg(x)),
            Err(_) => e.name.clone(),
        };
        if steady(&name) != steady(&e.name) { return Err(format!("이름이 \"{}\"에서 \"{}\"(으)로 바뀜. look을 다시 하세요", squeeze(&e.name, 40), squeeze(&name, 40))); }
        let mut t = Told { names: vec![name], button: is_button(kind) };
        let mut add = |n: String| if !n.is_empty() && !t.names.contains(&n) { t.names.push(n) };
        if kind != "text" && kind != "window" {
            let inside = self.texts(&e.el);
            // 글이 여럿 든 것은 단추가 아니라 카드다
            if t.button || inside.len() <= 4 { add(squeeze(&inside.join(" "), 120)); inside.into_iter().for_each(&mut add); }
        }
        // 글이나 그림을 누르면 그것을 품은 단추가 눌린다
        if !e.acts || matches!(kind, "text" | "image" | "group") {
            let mut at = e.el.clone();
            for _ in 0..5 {
                let Ok(up) = (unsafe { self.walker.GetParentElementBuildCache(&at, &self.single) }) else { break };
                let p = self.node(&up, e.hwnd, 1, "");
                if matches!(p.kind_name(), "window" | "doc" | "edit") { break; }
                if p.acts {
                    t.button |= is_button(p.kind_name());
                    // 감싼 단추에 이름이 없으면 그 안의 글들이 이름이다
                    let inside = self.texts(&up);
                    let whole = (t.button || inside.len() <= 4).then(|| squeeze(&inside.join(" "), 120));
                    for n in [p.name].into_iter().chain(whole).chain(if t.button { inside } else { vec![] }) { if !n.is_empty() && !t.names.contains(&n) { t.names.push(n); } }
                    break;
                }
                at = up;
            }
        }
        Ok(t)
    }

    /// 안에 든 글. 많으면 앞의 몇 개만.
    fn texts(&self, e: &IUIAutomationElement) -> Vec<String> {
        unsafe {
            let Ok(only) = self.auto.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TextControlTypeId.0)) else { return vec![] };
            let Ok(all) = e.FindAllBuildCache(TreeScope_Descendants, &only, &self.single) else { return vec![] };
            (0..all.Length().unwrap_or(0).min(8)).filter_map(|i| all.GetElement(i).ok()?.CachedName().ok()).map(|n| squeeze(&n.display().to_string(), 120)).filter(|n| !n.is_empty()).collect()
        }
    }

    /// 마우스 없이 굴린다. 요소나 그 바깥에 굴릴 수 있는 것이 없으면 None. 굴린 뒤의 위치(%)를 돌려준다.
    pub fn scroll(&self, e: &El, notches: i32) -> Option<f64> {
        unsafe {
            let mut cur = e.el.clone();
            for _ in 0..16 {
                if let Ok(p) = cur.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId) && p.CurrentVerticallyScrollable().is_ok_and(|b| b.as_bool()) {
                    let was = p.CurrentVerticalScrollPercent().ok()?;
                    let step = if notches > 0 { ScrollAmount_SmallIncrement } else { ScrollAmount_SmallDecrement };
                    // 휠 한 칸은 세 줄이다
                    for _ in 0..notches.abs() * 3 { if p.Scroll(ScrollAmount_NoAmount, step).is_err() { break; } }
                    let now = p.CurrentVerticalScrollPercent().ok()?;
                    let end = if notches > 0 { was >= 99.5 } else { was <= 0.5 };
                    return (now != was || end).then_some(now);
                }
                cur = self.walker.GetParentElement(&cur).ok()?;
            }
        }
        None
    }

    /// 글을 넣는 칸에 있는지만 본다.
    pub fn focus(&self) -> Focus {
        unsafe {
            let Ok(e) = self.auto.GetFocusedElement() else { return Focus::Other };
            if e.CurrentIsPassword().is_ok_and(|b| b.as_bool()) { return Focus::Password; }
            if e.CurrentControlType().is_ok_and(|t| t == UIA_EditControlTypeId) { Focus::Text } else { Focus::Other }
        }
    }
}

/// 지금 초점이 있는 곳.
pub enum Focus { Other, Text, Password }

/// 터미널에 찍힌 글. `all`이면 위로 지나간 것까지.
fn term_lines(e: &IUIAutomationElement, all: bool) -> Option<Vec<String>> {
    let mut out = vec![];
    unsafe {
        let p = e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?;
        let mut add = |r: IUIAutomationTextRange| if let Ok(t) = r.GetText(-1) {
            let t = t.display().to_string();
            out.extend(t.trim_end_matches(['\r', '\n']).split('\n').map(|l| l.trim_end().to_string()));
        };
        if all { add(p.DocumentRange().ok()?); } else {
            // 줄마다 하나씩 온다
            let v = p.GetVisibleRanges().ok()?;
            for i in 0..v.Length().ok()? { if let Ok(r) = v.GetElement(i) { add(r); } }
        }
    }
    while out.last().is_some_and(|l| l.is_empty()) { out.pop(); }
    Some(out)
}

pub fn squeeze(s: &str, max: usize) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= max { t } else { t.chars().take(max).collect::<String>() + "…" }
}

impl El {
    pub fn scrollback(&self) -> Option<Vec<String>> { term_lines(&self.el, true) }

    pub fn is_text(&self) -> bool { self.kind == UIA_TextControlTypeId }

    pub fn kind_name(&self) -> &'static str {
        #[allow(non_upper_case_globals)]
        match self.kind {
            UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => "button",
            UIA_EditControlTypeId => "edit",
            UIA_CheckBoxControlTypeId => "check",
            UIA_ComboBoxControlTypeId => "combo",
            UIA_HyperlinkControlTypeId => "link",
            UIA_ListItemControlTypeId | UIA_DataItemControlTypeId => "item",
            UIA_MenuItemControlTypeId => "menu",
            UIA_RadioButtonControlTypeId => "radio",
            UIA_TabItemControlTypeId => "tab",
            UIA_TreeItemControlTypeId => "tree",
            UIA_SliderControlTypeId => "slider",
            UIA_SpinnerControlTypeId => "spinner",
            UIA_DocumentControlTypeId => "doc",
            UIA_TextControlTypeId => "text",
            UIA_ImageControlTypeId => "image",
            UIA_HeaderItemControlTypeId => "header",
            UIA_WindowControlTypeId => "window",
            _ => "group",
        }
    }

    /// 목록에 보여 줄 만한 요소인지.
    pub fn useful(&self, all: bool) -> bool {
        if self.depth == 0 { return false; }
        let empty = self.rect.right <= self.rect.left || self.rect.bottom <= self.rect.top;
        if !all && (self.offscreen || empty) { return false; }
        if self.screen.is_some() { return true; }
        if self.is_text() { return !self.name.is_empty() && self.name != self.parent_name; }
        match self.kind_name() {
            "group" | "image" | "window" | "header" => self.acts && !self.name.is_empty(),
            "edit" | "doc" | "combo" => true,
            _ => !self.name.is_empty() || self.acts,
        }
    }

    /// 번호를 뺀 한 줄. 바뀐 것을 비교할 때도 쓴다.
    pub fn line(&self) -> String {
        let mut s = self.kind_name().to_string();
        if !self.name.is_empty() { s += &format!(" \"{}\"", self.name); }
        if self.password { s += " [비밀번호]"; }
        if self.screen.is_some() { s += " [터미널]"; }
        match &self.value {
            Some(v) if !v.is_empty() && *v != self.name => s += &format!(" = \"{v}\""),
            _ => {}
        }
        if self.toggle == Some(1) { s += " [켜짐]"; }
        if self.selected { s += " [선택]"; }
        if self.expanded == Some(1) { s += " [펼침]"; }
        if self.focused { s += " [포커스]"; }
        if !self.enabled { s += " [비활성]"; }
        s
    }

    pub fn center(&self) -> Result<(i32, i32), String> {
        unsafe {
            if self.el.CurrentIsOffscreen().is_ok_and(|b| b.as_bool())
                && let Ok(p) = self.el.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)
            {
                let _ = p.ScrollIntoView();
                std::thread::sleep(Duration::from_millis(120));
            }
            let mut p = POINT::default();
            if self.el.GetClickablePoint(&mut p).is_ok_and(|b| b.as_bool()) { return Ok((p.x, p.y)); }
            let r = self.el.CurrentBoundingRectangle().map_err(msg)?;
            if r.right <= r.left || r.bottom <= r.top { return Err("화면에 보이지 않는 요소".into()); }
            Ok(((r.left + r.right) / 2, (r.top + r.bottom) / 2))
        }
    }

    /// 마우스 없이 누른다. 그런 방법이 없는 요소면 None.
    pub fn press(&self, open: bool) -> Option<Result<&'static str, String>> {
        let done = |r: windows::core::Result<()>, how| Some(match r {
            Err(e) if !timed_out(&e) => Err(msg(e)),
            _ => Ok(how),
        });
        unsafe {
            let pick = matches!(self.kind_name(), "item" | "tree" | "tab" | "radio") && !open;
            if pick && let Ok(p) = self.el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                return done(p.Select(), "선택");
            }
            // Qt 앱에서 Invoke는 한 번 누르기다. 두 번 눌러야 열리는 항목은 열리지 않는다 (카카오톡)
            if open && self.el.CurrentFrameworkId().is_ok_and(|f| f == "Qt") { return None; }
            if let Ok(p) = self.el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                return done(p.Invoke(), "누름");
            }
            if open { return None; }
            if let Ok(p) = self.el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                return done(p.Toggle(), "전환");
            }
            if let Ok(p) = self.el.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) {
                let open = p.CurrentExpandCollapseState().is_ok_and(|s| s == ExpandCollapseState_Expanded);
                return done(if open { p.Collapse() } else { p.Expand() }, if open { "접음" } else { "펼침" });
            }
            // 예전 방식의 접근성만 갖춘 앱. 두 번 눌러야 하는 것은 한 번 누르기와 다르다
            if !matches!(self.kind_name(), "edit" | "doc" | "text" | "group" | "image" | "window")
                && let Ok(p) = self.el.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)
                && let Ok(what) = p.CurrentDefaultAction()
            {
                let what = what.display().to_string().to_lowercase();
                if !what.is_empty() && !what.contains("두 번") && !what.contains("double") { return done(p.DoDefaultAction(), "누름"); }
            }
        }
        None
    }

    pub fn set(&self, text: &str) -> Result<(), String> {
        unsafe {
            let p = self.el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .map_err(|_| "값을 바로 넣을 수 없는 칸. type을 쓰세요".to_string())?;
            if p.CurrentIsReadOnly().is_ok_and(|b| b.as_bool()) { return Err("읽기 전용 칸".into()); }
            p.SetValue(&BSTR::from(text)).map_err(msg)
        }
    }

    /// 값을 통째로 넣을 수 있는 칸인지.
    pub fn can_set(&self) -> bool {
        unsafe { self.el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).is_ok_and(|p| p.CurrentIsReadOnly().is_ok_and(|b| !b.as_bool())) }
    }

    /// 이 요소가 따로 가진 창 번호.
    pub fn native(&self) -> Option<Hwnd> {
        unsafe { self.el.CurrentNativeWindowHandle() }.ok().map(|w| w.0 as Hwnd).filter(|w| *w != 0)
    }

    /// 칸에 지금 들어 있는 글 전체.
    pub fn value_now(&self) -> Option<String> {
        unsafe {
            let p = self.el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok()?;
            Some(p.CurrentValue().ok()?.display().to_string())
        }
    }

    pub fn focus(&self) -> Result<(), String> {
        unsafe { self.el.SetFocus() }.map_err(msg)
    }

    pub fn has_focus(&self) -> bool {
        unsafe { self.el.CurrentHasKeyboardFocus() }.is_ok_and(|b| b.as_bool())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nameless_controls_use_their_tooltip() {
        let name = |n: &str, h: &str, k| called(n.into(), || h.into(), k);
        assert_eq!(name("", "재생 (F3)", UIA_ButtonControlTypeId), "재생 (F3)");
        assert_eq!(name("저장", "파일로 저장", UIA_ButtonControlTypeId), "저장");
        // 묶음이나 글에까지 붙이면 없던 줄이 생긴다
        assert_eq!(name("", "도움말", UIA_GroupControlTypeId), "");
    }

    /// 본 뒤에 다른 것으로 바뀐 단추는 누르지 않는다.
    #[test]
    fn only_numbers_may_change() {
        assert_eq!(steady("3개 남음"), steady("12개 남음"));
        assert_ne!(steady("다음"), steady("결제하기"));
        assert_ne!(steady("3개 담기"), steady("3개 결제"));
    }
}

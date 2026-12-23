//! 앞에서 조작하는 동안 화면 위쪽에 띄우는 알림. 눌리지 않고 키보드도 받지 않는다.
use crate::win::{h, work_area};
use std::sync::{Mutex, MutexGuard, OnceLock};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

static WINDOW: OnceLock<isize> = OnceLock::new();
const TEXT: &str = "Claude가 앞에서 조작 중 · 마우스를 움직이면 멈춤";

/// 진짜 마우스와 키보드를 쓰는 쪽과 승인 창을 띄우는 쪽이 번갈아 갖는다.
/// 치는 도중에 승인 창이 떠서 초점을 가져가면 치던 글이 승인 창의 단추를 누를 수 있다.
static STAGE: Mutex<()> = Mutex::new(());

/// 갖고 있는 동안 떠 있던 승인 창은 숨어 있다.
pub struct Stage { hidden: Vec<isize>, _turn: MutexGuard<'static, ()> }

pub fn stage() -> Stage {
    let turn = STAGE.lock().unwrap_or_else(|e| e.into_inner());
    let hidden: Vec<isize> = crate::win::dialogs();
    for w in &hidden { let _ = unsafe { ShowWindow(h(*w), SW_HIDE) }; }
    Stage { hidden, _turn: turn }
}

impl Drop for Stage {
    fn drop(&mut self) { for w in &self.hidden { let _ = unsafe { ShowWindow(h(*w), SW_SHOWNA) }; } }
}

/// 승인 창의 제목.
pub fn ask_title(code: &str) -> String { format!("PC 조작 승인 {code}") }

fn ask_window(code: &str) -> Option<HWND> { unsafe { FindWindowW(None, &HSTRING::from(ask_title(code))) }.ok() }

/// 그 번호의 승인 창이 떠 있는지. 엔진은 자기 창을 목록에 넣지 않아 스스로 누를 수 없다.
pub fn asking(code: &str) -> bool { ask_window(code).is_some() }

/// 승인 창을 닫는다. 누른 것으로 치지 않는다.
pub fn close(code: &str) {
    if let Some(w) = ask_window(code) { let _ = unsafe { PostMessageW(Some(w), WM_COMMAND, WPARAM(7), LPARAM(0)) }; }
}

/// 승인 창을 띄우는 일. 앞에서 조작하는 중이면 끝날 때까지 기다리고, 창이 뜰 때까지 조작이 시작되지 않게 한다. `show`는 띄웠는지를 준다.
pub fn ask(code: &str, show: impl FnOnce() -> bool) {
    let _turn = STAGE.lock().unwrap_or_else(|e| e.into_inner());
    if !show() { return; }
    // 만들어지고, 보이고, 초점을 가져가는 것이 차례로 일어난다. 초점은 못 가져갈 때도 있다
    let until = |n: u32, f: &dyn Fn(HWND) -> bool| (0..n).any(|_| { std::thread::sleep(std::time::Duration::from_millis(20)); ask_window(code).is_some_and(f) });
    if until(100, &|w| unsafe { IsWindowVisible(w) }.as_bool()) { until(15, &|w| unsafe { GetForegroundWindow() } == w); }
}

pub fn show(on: bool) {
    if !on && WINDOW.get().is_none() { return; }
    let win = *WINDOW.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("pc-engine-notice"), ..Default::default() };
            RegisterClassW(&class);
            let style = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
            let made = CreateWindowExW(style, w!("pc-engine-notice"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, None, None);
            let win = made.map(|w| w.0 as isize).unwrap_or(0);
            if win != 0 {
                let _ = SetLayeredWindowAttributes(h(win), COLORREF(0), 240, LWA_ALPHA);
                let round = DWMWCP_ROUND;
                let _ = DwmSetWindowAttribute(h(win), DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, 4);
            }
            let _ = tx.send(win);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
        });
        rx.recv().unwrap_or(0)
    });
    if win != 0 { let _ = unsafe { PostMessageW(Some(h(win)), WM_APP, WPARAM(on as usize), LPARAM(0)) }; }
}

/// 높이 `px`의 글꼴로 일하고 되돌린다.
unsafe fn with_font<T>(dc: HDC, px: i32, f: impl FnOnce() -> T) -> T {
    unsafe {
        let font = CreateFontW(-px, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Malgun Gothic"));
        let old = SelectObject(dc, font.into());
        let r = f();
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
        r
    }
}

extern "system" fn proc(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let (area, k) = work_area();
        let px = |v: f64| (v * k) as i32;
        let text: Vec<u16> = TEXT.encode_utf16().collect();
        match msg {
            WM_APP if wp.0 == 1 => {
                let dc = GetDC(Some(win));
                let mut s = SIZE::default();
                with_font(dc, px(14.0), || { let _ = GetTextExtentPoint32W(dc, &text, &mut s); });
                ReleaseDC(Some(win), dc);
                let (cw, ch) = (s.cx + px(36.0), s.cy + px(18.0));
                let _ = SetWindowPos(win, Some(HWND_TOPMOST), (area.left + area.right - cw) / 2, area.top + px(16.0), cw, ch, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                let _ = InvalidateRect(Some(win), None, true);
            }
            WM_APP => { let _ = ShowWindow(win, SW_HIDE); }
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(win, &mut p);
                let mut r = RECT::default();
                let _ = GetClientRect(win, &mut r);
                let back = CreateSolidBrush(COLORREF(0x00231f1f));
                FillRect(dc, &r, back);
                let _ = DeleteObject(back.into());
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0x00ffffff));
                let mut t = text.clone();
                with_font(dc, px(14.0), || DrawTextW(dc, &mut t, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE));
                let _ = EndPaint(win, &p);
            }
            _ => return DefWindowProcW(win, msg, wp, lp),
        }
        LRESULT(0)
    }
}

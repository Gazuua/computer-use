//! 창 찾기와 앞으로 가져오기. 지정한 창에만 입력이 가도록 확인한다.
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, DESKTOP_READOBJECTS, OpenInputDesktop};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

pub type Hwnd = isize;
pub type Procs = HashMap<u32, String>;

pub fn h(w: Hwnd) -> HWND {
    HWND(w as *mut _)
}

/// 프로세스 목록의 이름만 본다. 프로세스를 열지 않는다.
pub fn processes() -> Procs { family().into_iter().map(|(pid, (_, name))| (pid, name)).collect() }

/// 그 프로그램을 켠 것들을 거슬러 올라가며 그 이름인 것을 찾는다.
pub fn ancestor(mut pid: u32, name: &str) -> Option<u32> {
    let all = family();
    for _ in 0..32 {
        pid = all.get(&pid)?.0;
        if all.get(&pid)?.1.eq_ignore_ascii_case(name) { return Some(pid); }
    }
    None
}

/// 번호 -> (켠 것의 번호, 이름)
fn family() -> HashMap<u32, (u32, String)> {
    let mut out = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            out.insert(e.th32ProcessID, (e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n])));
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

pub fn pid_of(w: Hwnd) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h(w), Some(&mut pid)) };
    pid
}

/// 엔진 자신의 창(승인 창)은 조작 대상이 아니다.
fn own(w: Hwnd) -> bool {
    let pid = pid_of(w);
    pid == 0 || pid == std::process::id()
}

#[derive(Debug, Clone)]
pub struct Win {
    pub hwnd: Hwnd,
    pub pid: u32,
    pub app: String,
    pub title: String,
    pub minimized: bool,
    pub front: bool,
}

extern "system" fn collect(w: HWND, l: LPARAM) -> BOOL {
    unsafe { (*(l.0 as *mut Vec<Hwnd>)).push(w.0 as Hwnd) };
    true.into()
}

pub fn title(w: Hwnd) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(h(w), &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn cloaked(w: Hwnd) -> bool {
    let mut v = 0u32;
    unsafe {
        DwmGetWindowAttribute(h(w), DWMWA_CLOAKED, &mut v as *mut _ as *mut _, 4).is_ok() && v != 0
    }
}

pub fn rect(w: Hwnd) -> RECT {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(h(w), &mut r) };
    r
}

/// 눈에 보이는 창의 테두리. `rect`와 달리 둘레의 보이지 않는 여백이 빠진다.
fn frame(w: Hwnd) -> RECT {
    let mut r = RECT::default();
    let ok = unsafe { DwmGetWindowAttribute(h(w), DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32) }.is_ok();
    if ok && r.right > r.left { r } else { rect(w) }
}

/// 창과, 거기서 펼친 목록까지 담는 자리. 화면 밖은 뺀다.
pub fn with_popups(w: Hwnd) -> RECT {
    let mut r = frame(w);
    for p in popups(w).into_iter().map(rect) {
        // 창과 겹치지 않는 것은 다른 일로 뜬 것이다
        if p.left >= r.right || p.right <= r.left || p.top > r.bottom || p.bottom < r.top { continue; }
        // 말풍선의 그림자만 삐져나온 것으로 그림의 자리를 바꾸지 않는다
        let out = |edge: i32, to: i32| if (to - edge).abs() > 16 { to } else { edge };
        r = RECT { left: out(r.left, r.left.min(p.left)), top: out(r.top, r.top.min(p.top)), right: out(r.right, r.right.max(p.right)), bottom: out(r.bottom, r.bottom.max(p.bottom)) };
    }
    let g = |i| unsafe { GetSystemMetrics(i) };
    let (l, t) = (g(SM_XVIRTUALSCREEN), g(SM_YVIRTUALSCREEN));
    RECT { left: r.left.max(l), top: r.top.max(t), right: r.right.min(l + g(SM_CXVIRTUALSCREEN)), bottom: r.bottom.min(t + g(SM_CYVIRTUALSCREEN)) }
}

/// 주 모니터에서 작업 표시줄을 뺀 자리와 배율.
pub fn work_area() -> (RECT, f64) {
    let mut r = RECT::default();
    let _ = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), Default::default()) };
    (r, unsafe { GetDpiForSystem() }.max(96) as f64 / 96.0)
}

/// 잠금 화면이 떠 있는지. 그동안에는 보이지도 눌리지도 않는다.
/// 스스로 찍히지 않게 해 둔 창인지.
pub fn hides(w: Hwnd) -> bool {
    let mut how = 0;
    unsafe { GetWindowDisplayAffinity(h(w), &mut how) }.is_ok() && how != 0
}

/// 제목 줄과 테두리를 뺀 창의 속. 화면의 자리로.
pub fn body(w: Hwnd) -> Option<RECT> {
    let (mut c, mut at) = (RECT::default(), POINT::default());
    unsafe { GetClientRect(h(w), &mut c).ok()?; ClientToScreen(h(w), &mut at).ok().ok()?; }
    (c.right > 0 && c.bottom > 0).then(|| RECT { left: at.x, top: at.y, right: at.x + c.right, bottom: at.y + c.bottom })
}

/// 창이 있는 모니터의 배율. 100%가 1
pub fn zoom(w: Hwnd) -> f64 { unsafe { GetDpiForWindow(h(w)) }.max(96) as f64 / 96.0 }

pub fn locked() -> bool {
    match unsafe { OpenInputDesktop(Default::default(), false, DESKTOP_READOBJECTS) } {
        Ok(d) => { let _ = unsafe { CloseDesktop(d) }; false }
        Err(_) => true,
    }
}

/// 지금 열려 있고 조작할 수 있는 창인지.
pub fn usable(w: Hwnd) -> bool {
    w != 0 && !own(w) && shown(w)
}

pub fn is_browser(w: Hwnd) -> bool {
    class(w) == "Chrome_WidgetWin_1" && processes().get(&pid_of(w)).is_some_and(|n| n.eq_ignore_ascii_case("chrome.exe"))
}

fn shown(w: Hwnd) -> bool {
    !cloaked(w) && unsafe { IsWindowVisible(h(w)) }.as_bool()
}

pub fn info(w: Hwnd, procs: &Procs, front: Hwnd) -> Option<Win> {
    if own(w) || !shown(w) { return None; }
    let t = title(w);
    if t.is_empty() || t == "Program Manager" { return None; }
    let pid = pid_of(w);
    let app = procs.get(&pid)?.trim_end_matches(".exe").to_string();
    let min = unsafe { IsIconic(h(w)).as_bool() };
    let r = rect(w);
    if !min && (r.right - r.left < 2 || r.bottom - r.top < 2) { return None; }
    Some(Win { hwnd: w, pid, app, title: t, minimized: min, front: w == front })
}

/// 창 번호만. 제목은 읽지 않는다.
pub fn all() -> Vec<Hwnd> {
    let mut v: Vec<Hwnd> = vec![];
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut v as *mut _ as isize)) };
    v
}

/// 엔진이 띄운 승인 창들.
pub fn dialogs() -> Vec<Hwnd> {
    all().into_iter().filter(|w| pid_of(*w) == std::process::id() && shown(*w) && class(*w) == "#32770").collect()
}

/// 창을 1픽셀 옮겼다 되돌린다. 크롬이 보이는지를 다시 따져 보게 한다.
pub fn nudge(w: Hwnd) {
    let mut r = RECT::default();
    if unsafe { GetWindowRect(h(w), &mut r) }.is_err() { return; }
    for x in [r.left + 1, r.left] {
        let _ = unsafe { SetWindowPos(h(w), None, x, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn class(w: Hwnd) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h(w), &mut b) }.max(0) as usize;
    String::from_utf16_lossy(&b[..n])
}

/// 글 칸이면 (창 번호, 여러 줄인지). 읽기 전용과 비밀번호 칸은 아니다.
pub fn edit_box(w: Hwnd) -> Option<(Hwnd, bool)> {
    let c = class(w).to_lowercase();
    if !c.contains("edit") && !c.contains("textbox") { return None; }
    let style = unsafe { GetWindowLongPtrW(h(w), GWL_STYLE) } as i32;
    if style & (ES_READONLY | ES_PASSWORD) != 0 { return None; }
    Some((w, style & ES_MULTILINE != 0))
}

fn ask(w: Hwnd, msg: u32, a: usize, b: isize) -> Result<usize, String> {
    let mut out = 0;
    let r = unsafe { SendMessageTimeoutW(h(w), msg, WPARAM(a), LPARAM(b), SMTO_ABORTIFHUNG, 1500, Some(&mut out)) };
    if r.0 == 0 { Err("앱이 응답하지 않음".into()) } else { Ok(out) }
}

/// 글 칸에 지금 든 글.
pub fn text_of(w: Hwnd) -> String {
    let n = ask(w, WM_GETTEXTLENGTH, 0, 0).unwrap_or(0).min(1 << 20);
    let mut b = vec![0u16; n + 1];
    let n = ask(w, WM_GETTEXT, b.len(), b.as_mut_ptr() as isize).unwrap_or(0).min(n);
    String::from_utf16_lossy(&b[..n])
}

/// 창을 앞에 두지 않고 글 칸에 한 자 넣는다.
pub fn send_char(w: Hwnd, c: u16) -> Result<(), String> {
    ask(w, WM_CHAR, c as usize, 1).map(|_| ())
}

/// 창을 앞에 두지 않고 글 칸에 키를 보낸다. 대화 상자가 알아듣게 앱의 차례를 거친다.
pub fn send_key(w: Hwnd, vk: u16) -> Result<(), String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC, MapVirtualKeyW};
    let ext = matches!(vk, 0x21..=0x28 | 0x2D | 0x2E) as isize;
    let down = 1 | (unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as isize) << 16 | ext << 24;
    for (msg, l) in [(WM_KEYDOWN, down), (WM_KEYUP, down | 0b11 << 30)] {
        unsafe { PostMessageW(Some(h(w)), msg, WPARAM(vk as usize), LPARAM(l)) }.map_err(|e| e.message().to_string())?;
    }
    Ok(())
}

/// 응답이 없는 창. 이런 창을 찍거나 펼치라고 하면 돌아오지 않을 수 있다.
pub fn hung(w: Hwnd) -> bool { unsafe { IsHungAppWindow(h(w)) }.as_bool() }

/// 최소화된 창을 쓰던 창들 뒤에 펼쳐 둔다. 최소화된 채로는 읽지도 찍지도 못한다.
pub fn unfold(w: Hwnd) {
    if own(w) || !unsafe { IsIconic(h(w)) }.as_bool() || hung(w) { return; }
    unsafe {
        let _ = ShowWindow(h(w), SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(h(w), Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    std::thread::sleep(Duration::from_millis(200));
}

/// 사용자가 전체 화면으로 무언가를 보고 있는지 (영상, 게임, 발표).
pub fn fullscreen() -> bool {
    use windows::Win32::UI::Shell::*;
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| matches!(s, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE))
}

/// Windows Terminal이나 예전 콘솔 창인지.
pub fn is_terminal(w: Hwnd) -> bool {
    matches!(class(w).as_str(), "CASCADIA_HOSTING_WINDOW_CLASS" | "ConsoleWindowClass")
}

/// 크롬 창에서 `width`×`height` 크기의 웹 페이지가 그려지는 자리.
pub fn web_view(w: Hwnd, width: i32, height: i32) -> Option<RECT> {
    let fits = |r: &RECT| (r.right - r.left - width).abs() <= 4 && (r.bottom - r.top - height).abs() <= 4;
    let mut v: Vec<Hwnd> = vec![];
    let _ = unsafe { EnumChildWindows(Some(h(w)), Some(collect), LPARAM(&mut v as *mut _ as isize)) };
    let inner = v.into_iter().filter(|c| {
        class(*c) == "Chrome_RenderWidgetHostHWND" && unsafe { IsWindowVisible(h(*c)) }.as_bool()
    }).map(|c| {
        // rect()는 창 테두리를 빼는 값이라 안쪽 창에는 쓰지 않는다
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(h(c), &mut r) };
        r
    }).find(fits);
    if inner.is_some() { return inner; }
    // 새로 연 탭에는 안쪽 창이 없기도 하다. 폭이 창과 같으면 옆 패널이 없는 것이니 페이지는 창 아래쪽에 붙어 있다
    let c = body(w)?;
    let (wide, tall) = (c.right - c.left, c.bottom - c.top);
    let top = tall - height;
    // 위쪽 줄(탭·주소·북마크)이라기에 너무 높으면 아래에 개발자 도구가 있는 것이다
    let bar = 260 * unsafe { GetDpiForWindow(h(w)) }.max(96) as i32 / 96;
    ((wide - width).abs() <= 4 && (0..=bar).contains(&top)).then(|| RECT { left: c.left, top: c.top + top, right: c.left + width, bottom: c.bottom })
}

/// 열린 창 목록. 위에 있는 창부터.
pub fn list() -> Vec<Win> {
    let (procs, front) = (processes(), foreground());
    all().into_iter().filter_map(|w| info(w, &procs, front)).collect()
}

/// 앱 이름으로 먼저 찾는다. 이때 다른 앱의 창은 제목도 읽지 않는다. 없으면 제목으로 찾는다.
pub fn find(spec: &str) -> Option<Win> {
    let (procs, front, q) = (processes(), foreground(), spec.to_lowercase());
    let pick = |v: Vec<Win>| v.iter().find(|w| w.front).or_else(|| v.iter().find(|w| !w.minimized)).or(v.first()).cloned();
    let by_app = all().into_iter()
        .filter(|w| procs.get(&pid_of(*w)).is_some_and(|n| n.to_lowercase().contains(&q)))
        .filter_map(|w| info(w, &procs, front)).collect();
    pick(by_app).or_else(|| pick(list().into_iter().filter(|w| w.title.to_lowercase().contains(&q)).collect()))
}

/// 메뉴·콤보 목록처럼 제목 없이 위에 뜬 같은 앱의 창.
pub fn popups(target: Hwnd) -> Vec<Hwnd> {
    let pid = pid_of(target);
    let mut out = vec![];
    let mut cur = unsafe { GetWindow(h(target), GW_HWNDPREV) };
    while let Ok(w) = cur {
        if w.is_invalid() || out.len() > 8 { break; }
        let id = w.0 as Hwnd;
        if pid_of(id) == pid && shown(id) && title(id).is_empty() {
            let r = rect(id);
            if r.right - r.left > 8 && r.bottom - r.top > 8 { out.push(id); }
        }
        cur = unsafe { GetWindow(w, GW_HWNDPREV) };
    }
    out
}

/// 닫으라고 한다. 저장을 묻는 앱도 있어 실제로 닫혔는지는 따로 본다.
pub fn close(w: Hwnd) -> Result<(), String> {
    unsafe { PostMessageW(Some(h(w)), WM_CLOSE, WPARAM(0), LPARAM(0)) }.map_err(|e| e.message())
}

/// `w`가 딸려 있는 창들. 앱이 부른 안내 창이나 인증 창은 부른 창에 딸려 뜬다.
pub fn owners(w: Hwnd) -> Vec<Hwnd> {
    let mut out = vec![];
    let mut cur = w;
    while out.len() < 8 && let Ok(o) = unsafe { GetWindow(h(cur), GW_OWNER) } && !o.is_invalid() {
        cur = o.0 as Hwnd;
        out.push(cur);
    }
    out
}

pub fn foreground() -> Hwnd {
    unsafe { GetForegroundWindow().0 as Hwnd }
}

/// `f`가 앞에 있으면 `w`가 키보드를 받는 셈인지: `w`이거나, `w`가 띄운 창이거나, 제목 없는 딸린 창. 같은 프로그램의 다른 창(다른 대화방, 다른 문서)은 아니다.
fn stands_for(f: Hwnd, w: Hwnd) -> bool {
    f != 0 && (f == w || pid_of(f) == pid_of(w) && (title(f).is_empty() || owners(f).contains(&w) || owners(w).contains(&f)))
}

/// 지금 키보드 입력이 `w`로 가는지.
pub fn check_front(w: Hwnd) -> Result<(), String> {
    if stands_for(foreground(), w) { return Ok(()); }
    Err("대상 창이 앞에 있지 않아 입력을 보내지 않음".into())
}

pub fn activate(w: Hwnd) -> Result<(), String> {
    if own(w) { return Err("창이 닫혔음".into()); }
    let min = unsafe { IsIconic(h(w)).as_bool() };
    if foreground() == w && !min { return Ok(()); }
    if hung(w) { return Err(format!("앱이 응답하지 않음: {}", title(w))); }
    if min { let _ = unsafe { ShowWindow(h(w), SW_RESTORE) }; }
    for retry in [false, true] {
        if retry { crate::input::nudge(); }
        let _ = unsafe { SetForegroundWindow(h(w)) };
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(400) {
            let f = foreground();
            // 딸린 창이 앞에 남는 앱도 있지만, 막 넘어오는 중일 수 있어 조금 기다려 본다
            if f == w || t.elapsed() > Duration::from_millis(150) && stands_for(f, w) {
                std::thread::sleep(Duration::from_millis(if min { 200 } else { 30 }));
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    Err(format!("창을 앞으로 가져오지 못함: {}", title(w)))
}

/// 앞에 온 창이 키보드를 받을 준비가 됐는지. 창이 앞에 와도 초점은 조금 늦게 옮겨 간다.
pub fn has_keyboard(w: Hwnd) -> bool {
    let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(h(w), None), &mut g) }.is_ok() && !g.hwndFocus.is_invalid()
}

/// 클릭할 자리에 정말 그 창이 있는지. 다른 창이 덮고 있으면 거절한다.
pub fn guard_point(target: Hwnd, x: i32, y: i32) -> Result<(), String> {
    let hit = |r: RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    if own(target) { return Err("창이 닫혔음".into()); }
    if !hit(rect(target)) { return Err(format!("({x}, {y})는 창 밖")); }
    let pid = pid_of(target);
    let mut cur = unsafe { GetWindow(h(target), GW_HWNDPREV) };
    while let Ok(w) = cur {
        if w.is_invalid() { break; }
        let id = w.0 as Hwnd;
        let ex = unsafe { GetWindowLongPtrW(w, GWL_EXSTYLE) } as u32;
        // 같은 프로그램의 것이라도 딸린 창이 아니면 다른 대화방이나 문서다
        let other = pid_of(id) != pid || !stands_for(id, target);
        if other && ex & WS_EX_TRANSPARENT.0 == 0 && shown(id) && hit(rect(id)) {
            return Err("다른 창이 그 자리를 덮고 있어 클릭하지 않음".into());
        }
        cur = unsafe { GetWindow(w, GW_HWNDPREV) };
    }
    Ok(())
}

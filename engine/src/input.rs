//! 진짜 마우스·키보드 입력. 부르는 쪽(worker)이 대상 창을 먼저 확인한다.
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::Duration;
use windows::Win32::Foundation::POINT;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// 엔진이 마지막으로 보낸 때와, 사용자가 마지막으로 손댄 때 (Windows가 켜진 뒤로 센 ms)
static SENT: AtomicU32 = AtomicU32::new(0);
static USER: AtomicU32 = AtomicU32::new(0);

/// 마지막 입력이 엔진이 보낸 것이 아니면 사용자가 손댄 것이다.
fn notice_user() -> u32 {
    let mut l = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    let ok = unsafe { GetLastInputInfo(&mut l) }.as_bool();
    // 두 시각은 16ms쯤 어긋날 수 있다
    if ok && l.dwTime.wrapping_sub(SENT.load(SeqCst)) as i32 > 40 || USER.load(SeqCst) == 0 { USER.store(l.dwTime, SeqCst); }
    USER.load(SeqCst)
}

/// 사용자가 마우스나 키보드에서 손을 뗀 지 얼마나 됐는지. 엔진이 보낸 입력은 빼고 센다.
pub fn user_idle() -> Duration {
    Duration::from_millis(unsafe { GetTickCount() }.wrapping_sub(notice_user()) as u64)
}

fn send(v: &[INPUT]) -> Result<(), String> {
    notice_user();
    let n = unsafe { SendInput(v, size_of::<INPUT>() as i32) };
    SENT.store(unsafe { GetTickCount() }, SeqCst);
    if n as usize == v.len() { Ok(()) } else { Err("Windows가 입력을 막음".into()) }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, mouseData: data as u32, ..Default::default() } },
    }
}

fn kbd(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, ..Default::default() } },
    }
}

/// 제자리 이동. 창을 앞으로 가져올 권한을 얻는 데 쓴다.
pub fn nudge() {
    let _ = send(&[mouse(MOUSEEVENTF_MOVE, 0)]);
}

/// 꺼진 모니터를 켠다. 제자리 이동으로는 켜지지 않는다.
pub fn wake() {
    for d in [1, -1] {
        let mut m = mouse(MOUSEEVENTF_MOVE, 0);
        m.Anonymous.mi.dx = d;
        let _ = send(&[m]);
    }
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

pub fn move_to(x: i32, y: i32) -> Result<(), String> {
    unsafe { SetCursorPos(x, y) }.map_err(|e| e.message().to_string())?;
    std::thread::sleep(Duration::from_millis(12));
    Ok(())
}

/// 마우스를 진짜로 움직인 것처럼 옮긴다. 누른 채 끄는 동안에 쓴다.
pub fn glide_to(x: i32, y: i32) -> Result<(), String> {
    let g = |i| unsafe { GetSystemMetrics(i) };
    let (l, t, w, h) = (g(SM_XVIRTUALSCREEN), g(SM_YVIRTUALSCREEN), g(SM_CXVIRTUALSCREEN).max(2), g(SM_CYVIRTUALSCREEN).max(2));
    let mut m = mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, 0);
    // 0~65535로 나눈 자리. 칸의 가운데를 가리켜야 한 픽셀 밀리지 않는다
    let at = |v: i32, from: i32, size: i32| (((v - from) as i64 * 65536 + 32768) / size as i64) as i32;
    (m.Anonymous.mi.dx, m.Anonymous.mi.dy) = (at(x, l, w), at(y, t, h));
    send(&[m])
}

pub fn click(right: bool, times: u32) -> Result<(), String> {
    let (d, u) = if right { (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP) } else { (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP) };
    // 간격 없이 보내면 무시하는 앱이 있다 (카카오톡)
    for i in 0..times {
        if i > 0 { std::thread::sleep(Duration::from_millis(70)); }
        send(&[mouse(d, 0)])?;
        std::thread::sleep(Duration::from_millis(25));
        send(&[mouse(u, 0)])?;
    }
    Ok(())
}

pub fn button(down: bool) -> Result<(), String> {
    send(&[mouse(if down { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP }, 0)])
}

/// 양수면 아래로.
pub fn wheel(notches: i32) -> Result<(), String> {
    send(&[mouse(MOUSEEVENTF_WHEEL, -120 * notches)])
}

/// 한 칸보다 잘게 굴린다. 120이 한 칸이고, 양수면 오른쪽과 아래로.
pub fn wheel_by(dx: i32, dy: i32) -> Result<(), String> {
    if dy != 0 { send(&[mouse(MOUSEEVENTF_WHEEL, -dy)])?; }
    if dx != 0 { send(&[mouse(MOUSEEVENTF_HWHEEL, dx)])?; }
    Ok(())
}

/// 글자 묶음 하나. 입력기 상태와 상관없이 그대로 들어간다.
/// "-"만 실제 키로 친다. 글자 신호로 보내면 그다음 글자가 "-"로 바뀌는 앱이 있다 (카카오톡).
/// 다른 기호까지 실제 키로 치면 Shift가 섞이면서 빠지는 앱이 있다 (메모장).
pub fn text(chunk: &str) -> Result<(), String> {
    let mut v = vec![];
    for c in chunk.chars() {
        match c {
            '\n' => { v.push(kbd(VK_RETURN.0, 0, Default::default())); v.push(kbd(VK_RETURN.0, 0, KEYEVENTF_KEYUP)); }
            '\t' => { v.push(kbd(VK_TAB.0, 0, Default::default())); v.push(kbd(VK_TAB.0, 0, KEYEVENTF_KEYUP)); }
            '\r' => {}
            '-' => {
                let scan = unsafe { MapVirtualKeyW(VK_OEM_MINUS.0 as u32, MAPVK_VK_TO_VSC) as u16 };
                v.push(kbd(VK_OEM_MINUS.0, scan, Default::default()));
                v.push(kbd(VK_OEM_MINUS.0, scan, KEYEVENTF_KEYUP));
            }
            _ => for u in c.encode_utf16(&mut [0; 2]) {
                v.push(kbd(0, *u, KEYEVENTF_UNICODE));
                v.push(kbd(0, *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            },
        }
    }
    if v.is_empty() { Ok(()) } else { send(&v) }
}

fn vk(name: &str) -> Option<u16> {
    Some(match name {
        "ctrl" | "control" => VK_CONTROL.0,
        "alt" => VK_MENU.0,
        "shift" => VK_SHIFT.0,
        "win" => VK_LWIN.0,
        "enter" | "return" => VK_RETURN.0,
        "tab" => VK_TAB.0,
        "esc" | "escape" => VK_ESCAPE.0,
        "space" => VK_SPACE.0,
        "backspace" => VK_BACK.0,
        "delete" | "del" => VK_DELETE.0,
        "insert" => VK_INSERT.0,
        "home" => VK_HOME.0,
        "end" => VK_END.0,
        "pageup" | "pgup" => VK_PRIOR.0,
        "pagedown" | "pgdn" => VK_NEXT.0,
        "up" => VK_UP.0,
        "down" => VK_DOWN.0,
        "left" => VK_LEFT.0,
        "right" => VK_RIGHT.0,
        "hangul" => VK_HANGUL.0,
        "menu" => VK_APPS.0,
        "plus" => VK_OEM_PLUS.0,
        _ => {
            if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
                return (1..=24).contains(&n).then(|| VK_F1.0 + n - 1);
            }
            let mut it = name.chars();
            let c = it.next()?;
            if it.next().is_some() { return None; }
            match c {
                'a'..='z' => c.to_ascii_uppercase() as u16,
                '0'..='9' => c as u16,
                '-' => VK_OEM_MINUS.0,
                '=' => VK_OEM_PLUS.0,
                ',' => VK_OEM_COMMA.0,
                '.' => VK_OEM_PERIOD.0,
                '/' => VK_OEM_2.0,
                ';' => VK_OEM_1.0,
                '[' => VK_OEM_4.0,
                ']' => VK_OEM_6.0,
                _ => return None,
            }
        }
    })
}

/// "ctrl+shift+s" -> 가상 키 목록. 마지막이 본 키다.
pub fn parse(combo: &str) -> Result<Vec<u16>, String> {
    let v: Vec<u16> = combo.to_lowercase().split('+')
        .map(|p| vk(p.trim()).ok_or_else(|| format!("모르는 키: {combo}")))
        .collect::<Result<_, _>>()?;
    if v.is_empty() { Err("키가 비어 있음".into()) } else { Ok(v) }
}

pub fn press(keys: &[u16]) -> Result<(), String> {
    let ext = |k: u16| {
        let e = [VK_INSERT, VK_DELETE, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_LWIN, VK_APPS];
        if e.iter().any(|x| x.0 == k) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) }
    };
    let scan = |k: u16| unsafe { MapVirtualKeyW(k as u32, MAPVK_VK_TO_VSC) as u16 };
    let mut v: Vec<INPUT> = keys.iter().map(|k| kbd(*k, scan(*k), ext(*k))).collect();
    v.extend(keys.iter().rev().map(|k| kbd(*k, scan(*k), ext(*k) | KEYEVENTF_KEYUP)));
    send(&v)
}

/// 단축키 등록용 (수식 키, 본 키).
pub fn hotkey(combo: &str) -> Result<(HOT_KEY_MODIFIERS, u32), String> {
    let v = parse(combo)?;
    let mut m = MOD_NOREPEAT;
    for k in &v[..v.len() - 1] {
        m |= match *k {
            k if k == VK_CONTROL.0 => MOD_CONTROL,
            k if k == VK_MENU.0 => MOD_ALT,
            k if k == VK_SHIFT.0 => MOD_SHIFT,
            k if k == VK_LWIN.0 => MOD_WIN,
            _ => return Err(format!("단축키 형식이 아님: {combo}")),
        };
    }
    Ok((m, *v.last().unwrap() as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos() {
        assert_eq!(parse("Ctrl+Shift+S").unwrap(), [VK_CONTROL.0, VK_SHIFT.0, b'S' as u16]);
        assert_eq!(parse("f10").unwrap(), [VK_F10.0]);
        assert_eq!(parse("f").unwrap(), [b'F' as u16]);
        assert!(parse("ctrl+없음").is_err() && parse("f25").is_err() && parse("").is_err());
        assert!(hotkey("ctrl+alt+f10").is_ok() && hotkey("a+b").is_err());
    }
}

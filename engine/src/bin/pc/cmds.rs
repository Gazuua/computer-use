//! 추가 기능. `commands/`의 파일 하나가 명령 하나다.
//! `.json`은 저장한 순서를 엔진에 그대로 시키는 것이고(pc_engine::saved), `.py`는
//! 엔진 밖에서 따로 돌리고, 부른 쪽이 관리자면 그 권한을 떼고 켠다.
use pc_engine::saved::{self, Saved};
use std::path::PathBuf;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0};
use windows::Win32::Security::AppLocker::{SAFER_COMPUTE_TOKEN_FROM_LEVEL_FLAGS, SAFER_LEVEL_OPEN, SAFER_LEVELID_NORMALUSER, SAFER_SCOPEID_USER, SaferCloseLevel, SaferComputeTokenFromLevel, SaferCreateLevel};
use windows::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows::Win32::Security::{GetTokenInformation, PSID, SAFER_LEVEL_HANDLE, SID_AND_ATTRIBUTES, SetTokenInformation, TOKEN_ELEVATION, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenElevation, TokenIntegrityLevel};
use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
use windows::Win32::System::Threading::{CreateProcessAsUserW, GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcessToken, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW, WaitForSingleObject};
use windows::core::{PCWSTR, PWSTR, w};

/// 폴더 자리는 설치할 때 pc.exe 옆에 적어 둔다.
pub fn dir() -> Option<PathBuf> {
    let noted = || std::fs::read_to_string(std::env::current_exe().ok()?.with_file_name("commands.txt")).ok().map(|s| PathBuf::from(s.trim()));
    std::env::var_os("PC_COMMANDS").map(PathBuf::from).or_else(noted).filter(|d| d.is_dir())
}

/// 저장한 명령의 파일. 이 PC에 저장한 것이 먼저다.
pub fn saved_file(name: &str) -> Option<PathBuf> {
    [Some(saved::dir()), dir()].into_iter().flatten().map(|d| d.join(format!("{name}.json"))).find(|p| p.is_file())
}

pub struct Cmd { pub name: String, pub about: String, usage: String, places: Vec<String>, last: u64 }

impl Cmd {
    pub fn old(&self) -> bool { saved::is_old(self.last) }
}

/// 최근에 쓴 것부터. `_`로 시작하는 파일은 함께 쓰는 도우미라 뺀다.
pub fn list() -> Vec<Cmd> {
    let (mut v, ran): (Vec<Cmd>, _) = (vec![], pc_engine::sheets::last_runs());
    for p in [Some(saved::dir()), dir()].into_iter().flatten().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|f| f.path()) {
        let (Some(name), Some(kind)) = (p.file_stem().and_then(|n| n.to_str()), p.extension().and_then(|x| x.to_str())) else { continue };
        if name.starts_with(['_', '.']) || v.iter().any(|c| c.name == name) { continue; }
        let (about, usage, places) = match kind {
            "py" => (about(&std::fs::read_to_string(&p).unwrap_or_default()), format!("pc {name}"), vec![]),
            "json" => match Saved::load(&p) {
                Ok(s) => (if s.about.is_empty() { s.usage(name) } else { format!("{}: {}", s.about, s.usage(name)) }, s.usage(name), s.places()),
                Err(e) => (e, format!("pc {name}"), vec![]),
            },
            _ => continue,
        };
        // 사람이 만들어 넣은 파이썬은 숨기지 않는다
        let last = if kind == "py" { u64::MAX } else { ran.get(name).copied().unwrap_or(0).max(saved::made(&p)) };
        v.push(Cmd { name: name.into(), about, usage, places, last });
    }
    v.sort_by(|a, b| b.last.cmp(&a.last).then(a.name.cmp(&b.name)));
    v
}

/// 지금 보는 앱이나 사이트에 저장한 명령이 있으면 알려 주는 한 줄. `text`는 `look`이나 `do`의 답.
pub fn hint(text: &str) -> Option<(String, String)> {
    let place = text.lines().filter_map(saved::place_in).next_back()?;
    here(&place).map(|l| (place, l))
}

fn here(place: &str) -> Option<String> {
    let v: Vec<String> = list().into_iter().filter(|c| c.places.iter().any(|p| p == place) && !c.old()).take(8).map(|c| c.usage.trim_start_matches("pc ").to_string()).collect();
    (!v.is_empty()).then(|| format!("저장한 명령: {}", v.join(" · ")))
}

/// 같은 곳을 다루는 다른 명령들.
pub fn beside(name: &str, places: &[String]) -> Vec<String> {
    list().into_iter().filter(|c| c.name != name && c.places.iter().any(|p| places.contains(p))).take(8).map(|c| c.about).collect()
}

fn about(src: &str) -> String {
    let s = src.trim_start_matches('\u{feff}').trim_start();
    let Some(s) = s.strip_prefix("\"\"\"") else { return String::new() };
    s.split("\"\"\"").next().unwrap_or("").trim().lines().next().unwrap_or("").trim().to_string()
}

/// 그런 명령이 없으면 None, 있으면 돌리고 끝난 코드를 준다.
pub fn run(name: &str, args: &[String]) -> Option<Result<u32, String>> {
    if name.starts_with(['_', '.']) { return None; }
    // 이 PC에만 두는 것이 먼저다. 그것도 commands의 도우미(_pc.py)를 쓴다
    let file = [Some(saved::dir()), dir()].into_iter().flatten().map(|d| d.join(format!("{name}.py"))).find(|p| p.is_file())?;
    // SAFETY: 아직 다른 스레드가 없다
    unsafe {
        std::env::set_var("PYTHONUTF8", "1");
        std::env::set_var("PYTHONDONTWRITEBYTECODE", "1");
        if let Some(d) = dir() { std::env::set_var("PYTHONPATH", d); }
    }
    let mut all = vec!["python".to_string(), file.to_string_lossy().into_owned()];
    all.extend_from_slice(args);
    Some(if elevated() { lowered(&all) } else {
        std::process::Command::new(&all[0]).args(&all[1..]).status().map(|s| s.code().unwrap_or(1) as u32).map_err(|e| format!("파이썬을 켜지 못함: {e}"))
    })
}

fn elevated() -> bool {
    unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() { return false; }
        let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0);
        let r = GetTokenInformation(tok, TokenElevation, Some(&mut e as *mut _ as *mut _), size_of_val(&e) as u32, &mut n);
        let _ = CloseHandle(tok);
        r.is_ok() && e.TokenIsElevated != 0
    }
}

/// 보통 권한의 토큰으로 켠다. 입출력은 그대로 물려준다.
fn lowered(args: &[String]) -> Result<u32, String> {
    let mut line: Vec<u16> = args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ").encode_utf16().chain([0]).collect();
    unsafe {
        let mut go = || -> windows::core::Result<u32> {
            let (mut level, mut tok, mut low) = (SAFER_LEVEL_HANDLE::default(), HANDLE::default(), PSID::default());
            SaferCreateLevel(SAFER_SCOPEID_USER, SAFER_LEVELID_NORMALUSER, SAFER_LEVEL_OPEN, &mut level, None)?;
            let made = SaferComputeTokenFromLevel(level, None, &mut tok, SAFER_COMPUTE_TOKEN_FROM_LEVEL_FLAGS(0), None);
            let _ = SaferCloseLevel(level);
            made?;
            // 무결성 수준은 따로 내려야 한다. S-1-16-8192 = 보통
            ConvertStringSidToSidW(w!("S-1-16-8192"), &mut low)?;
            let label = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: low, Attributes: 0x20 } };
            SetTokenInformation(tok, TokenIntegrityLevel, &label as *const _ as *const _, size_of_val(&label) as u32)?;

            let std = |n| GetStdHandle(n).inspect(|h| { let _ = SetHandleInformation(*h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT); }).unwrap_or_default();
            let start = STARTUPINFOW {
                cb: size_of::<STARTUPINFOW>() as u32, dwFlags: STARTF_USESTDHANDLES,
                hStdInput: std(STD_INPUT_HANDLE), hStdOutput: std(STD_OUTPUT_HANDLE), hStdError: std(STD_ERROR_HANDLE), ..Default::default()
            };
            let mut p = PROCESS_INFORMATION::default();
            let made = CreateProcessAsUserW(Some(tok), PCWSTR::null(), Some(PWSTR(line.as_mut_ptr())), None, None, true, PROCESS_CREATION_FLAGS(0), None, PCWSTR::null(), &start, &mut p);
            let _ = CloseHandle(tok);
            made?;
            let mut code = 1;
            if WaitForSingleObject(p.hProcess, INFINITE) == WAIT_OBJECT_0 { GetExitCodeProcess(p.hProcess, &mut code)?; }
            let _ = CloseHandle(p.hThread);
            let _ = CloseHandle(p.hProcess);
            Ok(code)
        };
        go().map_err(|e| format!("파이썬을 켜지 못함: {e}"))
    }
}

/// 윈도우 프로그램이 읽는 방식으로 따옴표를 친다.
fn quote(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '\n', '"']) { return a.into(); }
    let (mut o, mut back) = (String::from("\""), 0);
    for c in a.chars() {
        match c {
            '\\' => { back += 1; continue }
            '"' => o.push_str(&"\\".repeat(back * 2 + 1)),
            _ => o.push_str(&"\\".repeat(back)),
        }
        back = 0;
        o.push(c);
    }
    o.push_str(&"\\".repeat(back * 2));
    o + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        for (a, b) in [("a", "a"), ("", "\"\""), ("a b", "\"a b\""), (r"C:\x y\", r#""C:\x y\\""#), (r#"a"b"#, r#""a\"b""#), (r#"a\"b"#, r#""a\\\"b""#), (r"a\b", r"a\b")] { assert_eq!(quote(a), b); }
    }

    #[test]
    fn first_line_is_the_description() {
        assert_eq!(about("\"\"\"표 저장: pc table\n\n자세히\n\"\"\"\nimport os"), "표 저장: pc table");
        assert_eq!(about("\"\"\"한 줄\"\"\""), "한 줄");
        assert_eq!(about("import os"), "");
    }
}

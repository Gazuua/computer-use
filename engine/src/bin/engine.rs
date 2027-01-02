//! 상시 실행되는 엔진. 이 PC의 같은 사용자만 파이프로 말을 걸 수 있다.
#![windows_subsystem = "windows"]
use pc_engine::chrome::Link;
use pc_engine::clock::Clock;
use pc_engine::desk::{Card, Desk};
use pc_engine::droid::Droid;
use pc_engine::hand::Hand;
use pc_engine::lane::{Lane, Lanes};
use pc_engine::notice;
use pc_engine::phone::Phone;
use pc_engine::policy::Policy;
use pc_engine::proto::{Ask, Request, Response};
use pc_engine::worker::{STOP, Shared, Worker};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::RegisterHotKey;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PWSTR};
use std::time::Duration;

/// extension/manifest.json의 key에서 정해지는 확장 번호
const EXTENSION: &str = "pgkbmammbmeccbbdllnnmjbnhcepipci";
const HOST: &str = "io.github.gazuua.pc";

fn arg(name: &str) -> Option<String> {
    let mut a = std::env::args();
    a.find(|x| x == name).and_then(|_| a.next())
}

fn my_sid() -> windows::core::Result<String> {
    unsafe {
        let mut tok = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok)?;
        let mut buf = [0u64; 32];
        let mut n = 0;
        let r = GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr() as *mut _), size_of_val(&buf) as u32, &mut n);
        let _ = CloseHandle(tok);
        r?;
        let mut s = PWSTR::null();
        ConvertSidToStringSidW((*(buf.as_ptr() as *const TOKEN_USER)).User.Sid, &mut s)?;
        Ok(s.to_string().unwrap_or_default())
    }
}

/// 말을 건 프로그램을 켠 Claude Code 세션. 어느 것이든 모르면 빈 글이고, 그런 것끼리는 「방금 쓰던 곳」을 함께 쓴다.
fn session(pipe: HANDLE) -> String {
    let mut pid = 0;
    if unsafe { GetNamedPipeClientProcessId(pipe, &mut pid) }.is_err() { return String::new(); }
    pc_engine::win::ancestor(pid, "claude.exe").map(|p| p.to_string()).unwrap_or_default()
}

fn serve(pipe: HANDLE, lanes: &Lanes, desk: &Desk, link: &Link, hand: &Hand, droid: &Droid, phone: &std::path::Path) {
    let mut f = unsafe { File::from_raw_handle(pipe.0) };
    let mut line = String::new();
    // 폰이 보내는 화면 그림까지 들어갈 만큼
    let read = BufReader::new((&mut f).take(1 << 24)).read_line(&mut line);
    if read.is_err() || line.is_empty() { return; }
    let say = |ok, text: String| (Response { ok, text, bytes: 0 }, vec![]);
    let mut who = String::new();
    let (mut head, body) = match serde_json::from_str::<Ask>(&line).map(|a| { who = a.who; a.req }) {
        Err(e) => say(false, format!("요청 형식 오류: {e}")),
        // 여기 있는 것은 작업 중에도 바로 답한다
        Ok(Request::Bridge) => return link.attach(f),
        // 잠근 것만 오가므로 누가 불러도 내용은 폰만 안다
        Ok(Request::Frame { code, since }) => match hand.frame(&code, since) { Ok(b) => (Response { ok: true, text: String::new(), bytes: 0 }, b), Err(e) => say(false, e) },
        Ok(Request::Input { code, n, data }) => match hand.input(&code, n, &data) { Ok(b) => (Response { ok: true, text: String::new(), bytes: 0 }, b), Err(e) => say(false, e) },
        Ok(Request::DroidOpen { key, eph, sig }) => match droid.open(&key, &eph, &sig) { Ok(t) => say(true, t), Err(e) => say(false, e) },
        Ok(Request::DroidNext { sid, n, data, wait }) => match pc_engine::phone::unhex(&data).ok_or("형식 오류".to_string()).and_then(|d| droid.next(&sid, n, &d, wait)) { Ok(b) => (Response { ok: true, text: String::new(), bytes: 0 }, b), Err(e) => say(false, e) },
        Ok(Request::Reload) if hand.busy() => say(false, "사용자가 폰에서 직접 하는 중".into()),
        Ok(Request::Reload) => match link.reload() { Ok(t) => say(true, t), Err(e) => say(false, e) },
        Ok(Request::Stop) => { STOP.store(true, Ordering::SeqCst); say(true, "정지함".into()) }
        Ok(Request::Status) => {
            let phone = match Phone::load(phone) { None => "폰 등록 안 됨", Some(_) if desk.phone_near() => "폰 연결됨", Some(_) => "폰 끊김" };
            let chrome = if link.up() { "크롬 연결됨" } else { "크롬 연결 안 됨" };
 let droid = match (droid.known(), droid.up()) { (false, _) => String::new(), (_, false) => ", 폰 조작 끊김".into(), _ => format!(", 폰 조작 연결됨 {}", droid.about()["version"].as_str().unwrap_or_default()).trim_end().to_string() };
            say(true, format!("엔진 켜짐{}, {phone}, {chrome}{droid}", if STOP.load(Ordering::SeqCst) { ", 정지 상태" } else if NO_KEY.load(Ordering::SeqCst) { ", 긴급 정지 키 없음" } else { "" }))
        }
        Ok(Request::Wait { code, secs }) if matches!(code.as_str(), "phone" | "폰") => match droid.back(Duration::from_secs(if secs == 0 { u32::MAX as u64 } else { secs })) { Ok(t) => say(true, t), Err(e) => say(false, e) },
        Ok(Request::Wait { code, secs }) => (desk.wait(&code, Duration::from_secs(if secs == 0 { u32::MAX as u64 } else { secs })), vec![]),
        Ok(Request::Fetch { what }) => match desk.fetch(&what) { Ok(t) => say(true, t), Err(e) => say(false, e) },
        Ok(Request::Board { since, wait, app }) => {
            desk.set_app(app);
            let mut b = desk.board(since, Duration::from_secs(wait.min(30)));
            b["phone"] = Phone::load(phone).map(|p| p.digits()).unwrap_or_default().into();
            say(true, b.to_string())
        }
        Ok(req) => {
            if who.is_empty() { who = session(pipe); }
            lanes.handle(&who, req)
        }
    };
    head.bytes = body.len();
    let mut out = serde_json::to_vec(&head).unwrap_or_default();
    out.push(b'\n');
    out.extend(body);
    let _ = f.write_all(&out);
    let _ = f.sync_all();
    unsafe { let _ = DisconnectNamedPipe(pipe); }
}

/// 긴급 정지 키를 쓸 수 없는지. 정지를 푸는 길도 이 키뿐이라 모르고 지나가면 안 된다.
static NO_KEY: AtomicBool = AtomicBool::new(false);

/// `desk`가 있으면 등록하지 못했을 때 폰에 알린다.
fn hotkey(combo: String, desk: Option<Arc<Desk>>) {
    std::thread::spawn(move || unsafe {
        if !pc_engine::input::hotkey(&combo).is_ok_and(|(m, k)| RegisterHotKey(None, 1, m, k).is_ok()) {
            NO_KEY.store(true, Ordering::SeqCst);
            if let Some(d) = desk { d.tell("긴급 정지 키", &format!("{combo}를 쓸 수 없음. 다른 프로그램이 쓰거나 policy.toml에 잘못 적혀 있음"), false); }
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_HOTKEY {
                let on = !STOP.fetch_xor(true, Ordering::SeqCst);
                let _ = MessageBeep(if on { MB_ICONERROR } else { MB_OK });
            }
        }
    });
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn MessageBoxTimeoutW(owner: isize, text: *const u16, title: *const u16, style: u32, lang: u16, ms: u32) -> i32;
}

/// PC 화면의 승인 창. 폰이나 대화에서 먼저 끝나면 닫는다. PC와 폰의 것이 함께 떠 있을 수 있다.
/// 엔진은 자기 창을 보지도 누르지도 못한다. 같은 곳에서 다른 조작을 시작하면 기다리던 요청도 취소된다.
fn window(desk: Arc<Desk>, lanes: Arc<Lanes>, secs: u64) {
    let mut rev = 0;
    loop {
        let (r, card) = desk.next(rev);
        rev = r;
        // 일정은 폰으로만 묻는다. 쓰던 창 위에 불쑥 뜨지 않게
        if card.lane == Lane::Clock { continue; }
        let (desk, lanes) = (desk.clone(), lanes.clone());
        std::thread::spawn(move || ask(&desk, &lanes, card, secs));
    }
}

fn ask(desk: &Desk, lanes: &Lanes, card: Card, secs: u64) {
    let body: serde_json::Value = serde_json::from_str(&card.body).unwrap_or_default();
    let facts: String = body["facts"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).map(|f| format!("{f}\n")).collect();
    let (text, title) = (HSTRING::from(format!("{}\n{}\n\n{facts}\n실행하려면 「확인」을 누르세요.", card.what, card.place)), HSTRING::from(notice::ask_title(&card.code)));
    let (tx, rx) = channel();
    let code = card.code.clone();
    notice::ask(&code, || {
        // 앞에서 하던 조작을 기다리는 사이 끝났을 수 있다
        if !desk.waiting(&code) { return false; }
        let left = if card.until == 0 { u64::MAX } else { card.until.saturating_sub(pc_engine::desk::now_ms()).max(1) };
        // u32::MAX는 제한 없음
        let ms = left.min(if secs == 0 { u64::MAX } else { secs * 1000 }).min(u32::MAX as u64) as u32;
        std::thread::spawn(move || {
            // 확인/취소, 경고, 기본 단추는 「취소」, 항상 위. 예/아니요로 두면 다른 데 치던 y 한 글자로 승인된다
            let _ = tx.send(unsafe { MessageBoxTimeoutW(0, text.as_ptr(), title.as_ptr(), 0x1 | 0x30 | 0x100 | 0x40000, 0, ms) });
        });
        true
    });
    loop {
        let code = code.clone();
        let req = match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(1) => Request::Approve { code, note: "(PC 승인 창에서 확인)".into() },
            Ok(2) => Request::Deny { code },
            Ok(_) | Err(RecvTimeoutError::Disconnected) => return,
            Err(_) if desk.waiting(&code) => continue,
            Err(_) => {
                // 창이 막 뜨는 중이면 아직 못 찾을 수 있어 닫힐 때까지 되풀이한다
                while let Err(RecvTimeoutError::Timeout) = rx.recv_timeout(Duration::from_millis(50)) { notice::close(&code); }
                return;
            }
        };
        lanes.handle("", req);
        return;
    }
}

fn running(names: &[&str]) -> bool {
    pc_engine::win::processes().iter().any(|(pid, n)| *pid != std::process::id() && names.iter().any(|x| n.eq_ignore_ascii_case(x)))
}

fn schtasks(args: &[&str]) -> Result<(), String> {
    let o = std::process::Command::new("schtasks").args(args).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err(format!("schtasks {} 실패", args[0])) }
}

const TASKS: [&str; 2] = ["pc-engine", "pc-relay"];

/// 바꾸는 사이에 스케줄러가 옛것을 다시 켜지 않게 꺼 두고, 잘못되면 되돌린다.
fn install() -> Result<(), String> {
    for n in TASKS { let _ = schtasks(&["/Change", "/TN", n, "/DISABLE"]); }
    let r = replace();
    if r.is_err() { for n in TASKS { let _ = schtasks(&["/Change", "/TN", n, "/ENABLE"]); let _ = schtasks(&["/Run", "/TN", n]); } }
    r
}

/// 관리자만 고칠 수 있는 폴더에 복사하고, 로그인할 때 관리자 권한으로 켜지게 등록한다.
fn replace() -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    let from = std::env::current_exe().map_err(e)?.parent().map(PathBuf::from).unwrap_or_default();
    let to = PathBuf::from(std::env::var("ProgramFiles").map_err(|e| e.to_string())?).join("pc-engine");

    // 켜짐/꺼짐이 바뀔 때까지 기다린다
    let wait = |names: &[&str], on: bool, secs: u64| {
        let end = std::time::Instant::now() + Duration::from_secs(secs);
        while running(names) != on && std::time::Instant::now() < end { std::thread::sleep(Duration::from_millis(100)); }
        running(names) == on
    };
    for n in TASKS { let _ = schtasks(&["/End", "/TN", n]); }
    if !wait(&["pc-engine.exe", "pc-relay.exe"], false, 15) {
        return Err("켜져 있는 엔진이 꺼지지 않음. 시험이 돌고 있으면 끝난 뒤 다시 하세요".into());
    }
    std::fs::create_dir_all(&to).map_err(e)?;
    for f in ["pc-engine.exe", "pc.exe", "pc-relay.exe", "pc-bridge.exe"] {
        // Claude나 크롬이 켜 둔 파일은 덮어쓸 수 없지만 이름은 바꿀 수 있다. 쓰던 쪽은 다시 켤 때 새것을 쓴다
        let (new, old) = (to.join(f), to.join(format!("{f}.old")));
        let _ = std::fs::remove_file(&old);
        if std::fs::copy(from.join(f), &new).is_err() {
            let aside = if old.exists() { to.join(format!("{f}.{}.old", pc_engine::desk::now_ms())) } else { old };
            std::fs::rename(&new, &aside).and_then(|_| std::fs::copy(from.join(f), &new)).map_err(|e| format!("{f} 복사 실패: {e}"))?;
        }
    }
    // 추가 기능 폴더. 관리자만 고칠 수 있는 곳에 자리를 적어 둔다
    if let Some(d) = from.ancestors().map(|p| p.join("commands")).find(|p| p.join("_pc.py").exists()) {
        std::fs::write(to.join("commands.txt"), d.to_string_lossy().as_bytes()).map_err(e)?;
    }
    // 크롬이 pc-bridge를 찾는 곳. 이 확장만 부를 수 있다
    let host = to.join(format!("{HOST}.json"));
    let about = serde_json::json!({
        "name": HOST, "description": "PC 조작 엔진과 크롬을 잇는다", "path": to.join("pc-bridge.exe"), "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{EXTENSION}/")],
    });
    std::fs::write(&host, about.to_string()).map_err(e)?;
    let reg = std::process::Command::new("reg")
        .args(["add", &format!(r"HKCU\Software\Google\Chrome\NativeMessagingHosts\{HOST}"), "/ve", "/t", "REG_SZ", "/f", "/d"]).arg(&host).output().map_err(e)?;
    if !reg.status.success() { return Err("크롬 연결 등록 실패".into()); }
    let policy = to.join("policy.toml");
    if !policy.exists() { std::fs::write(&policy, pc_engine::policy::DEFAULT_FILE).map_err(e)?; }

    let sid = my_sid().map_err(|e| e.to_string())?;
    let xml = |about: &str, level: &str, exe: &str| format!(r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>{about}</Description></RegistrationInfo>
  <Triggers>
    <TimeTrigger><Repetition><Interval>PT5M</Interval></Repetition><StartBoundary>2026-01-01T00:00:00</StartBoundary><Enabled>true</Enabled></TimeTrigger>
    <LogonTrigger><Enabled>true</Enabled><UserId>{sid}</UserId></LogonTrigger>
  </Triggers>
  <Principals><Principal id="A"><UserId>{sid}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>{level}</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority>
    <RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure>
  </Settings>
  <Actions Context="A"><Exec><Command>{}</Command></Exec></Actions>
</Task>"#, to.join(exe).display());
    for (name, about, level) in [("pc-engine", "PC 조작 엔진", "HighestAvailable"), ("pc-relay", "PC 조작 엔진과 폰 앱을 잇는 중계", "LeastPrivilege")] {
        let exe = format!("{name}.exe");
        let file = to.join("task.xml");
        let utf16: Vec<u8> = [0xFEFFu16].into_iter().chain(xml(about, level, &exe).encode_utf16()).flat_map(u16::to_le_bytes).collect();
        std::fs::write(&file, utf16).map_err(e)?;
        let made = schtasks(&["/Create", "/F", "/TN", name, "/XML", &file.to_string_lossy()]);
        let _ = std::fs::remove_file(&file);
        made?;
        let mut on = false;
        for _ in 0..5 {
            schtasks(&["/Run", "/TN", name])?;
            if wait(&[&exe], true, 3) { on = true; break; }
        }
        if !on { return Err(format!("설치했지만 {name}이 켜지지 않음")); }
    }
    Ok(())
}

/// 폰을 등록한다. 폰 화면의 여덟 자리와 맞는 열쇠만, 관리자만 고칠 수 있는 폴더에 적는다.
fn enroll(digits: &str, home: &std::path::Path, name: &str) -> Result<(), String> {
    let to = home.join(name);
    if digits == "off" { return std::fs::remove_file(to).map_err(|e| e.to_string()); }
    let p = Phone::load(&pc_engine::relay_dir().join(name)).ok_or("폰에서 온 등록 요청이 없음")?;
    let d: String = digits.chars().filter(char::is_ascii_digit).collect();
    if d != p.digits() { return Err("폰 화면의 번호와 다름".into()); }
    std::fs::write(to, serde_json::to_vec(&p).unwrap()).map_err(|e| format!("등록 실패 (관리자 권한 필요): {e}"))
}

fn log_dir() -> PathBuf {
    arg("--log").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var("ProgramData").unwrap_or("C:\\ProgramData".into())).join("pc-engine\\log"))
}

/// 왜 꺼졌거나 잘못됐는지. 콘솔이 없어 적어 두지 않으면 사라진다.
fn note(text: &str) {
    let _ = std::fs::create_dir_all(log_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_dir().join("engine.txt")) {
        let _ = writeln!(f, "{} {}", pc_engine::clock::now(), pc_engine::worker::mask(&pc_engine::uia::squeeze(text, 300)));
    }
}

fn main() -> Result<(), String> {
    if std::env::args().any(|a| a == "--install") { return install(); }
    std::panic::set_hook(Box::new(|i| {
        // 까닭에는 화면의 글이 섞일 수 있어 자리만 적는다
        note(&format!("내부 오류 {}", i.location().map(|l| l.to_string()).unwrap_or_default()));
    }));
    run().inspect_err(|e| note(&format!("꺼짐: {e}")))
}

fn run() -> Result<(), String> {
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let home = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
    if let Some(d) = arg("--phone") { return enroll(&d, &home, "phone.json"); }
    if let Some(d) = arg("--droid") { return enroll(&d, &home, "droid.json"); }
    let phone = arg("--phone-file").map(PathBuf::from).unwrap_or(home.join("phone.json"));
    let desk = Arc::new(Desk::new());
    let link = Arc::new(Link::default());
    let droid = Arc::new(Droid::new(arg("--droid-file").map(PathBuf::from).unwrap_or(home.join("droid.json"))));
    let hand = Arc::new(Hand::new(link.clone(), desk.clone()));
    let policy = Policy::load(&arg("--policy").map(PathBuf::from).unwrap_or(home.join("policy.toml")))?;
    let log = log_dir();
    let name = HSTRING::from(arg("--pipe").unwrap_or(pc_engine::PIPE.into()));

    let sid = my_sid().map_err(|e| e.to_string())?;
    let sddl = HSTRING::from(format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})"));
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, 1, &mut sd, None) }.map_err(|e| e.to_string())?;
    let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };

    hotkey(policy.stop_key.clone(), arg("--pipe").is_none().then(|| desk.clone()));
    let recents = Arc::default();
    let (lanes, pc_jobs, phone_jobs) = Lanes::new(desk.clone(), Arc::clone(&recents));
    let lanes = Arc::new(lanes);
    if policy.ask_window {
        let (d, l, secs) = (desk.clone(), lanes.clone(), policy.ask_seconds);
        std::thread::spawn(move || window(d, l, secs));
    }
    let shared = Shared { pol: policy, log, phone: phone.clone(), desk: desk.clone(), link: link.clone(), hand: hand.clone(), droid: droid.clone(), recents };
    for (lane, jobs) in [(Lane::Pc, pc_jobs), (Lane::Phone, phone_jobs)] {
        let s = shared.clone();
        std::thread::spawn(move || match Worker::new(lane, s) { Ok(w) => w.serve(jobs), Err(_) => std::process::exit(2) });
    }

    // 시험용 엔진은 시켰을 때만 시계를 본다. 진짜 일정을 가짜 폰에서 하고 했다고 적으면 안 된다
    let unit = arg("--clock").and_then(|ms| ms.parse().ok()).or(arg("--pipe").is_none().then_some(1000)).map(Duration::from_millis);
    let mut clock = unit.map(|unit| Clock { lanes: lanes.clone(), desk: desk.clone(), droid: droid.clone(), hand: hand.clone(), unit });

    let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
    loop {
        let pipe = unsafe {
            CreateNamedPipeW(&name, PIPE_ACCESS_DUPLEX | first, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES, 1 << 16, 1 << 16, 0, Some(&sa))
        };
        if pipe.is_invalid() { return Err("이미 켜져 있거나 파이프를 만들 수 없음".into()); }
        // 엔진이 하나뿐인 것을 안 다음에 켠다. 둘이 같은 일을 하지 않게
        if let Some(c) = clock.take() { std::thread::spawn(move || c.serve()); }
        first = FILE_FLAGS_AND_ATTRIBUTES(0);
        let up = unsafe { ConnectNamedPipe(pipe, None) };
        if up.is_err() && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
            unsafe { let _ = CloseHandle(pipe); }
            continue;
        }
        let (p, lanes, desk, link, hand, droid, phone) = (pipe.0 as isize, lanes.clone(), desk.clone(), link.clone(), hand.clone(), droid.clone(), phone.clone());
        std::thread::spawn(move || serve(HANDLE(p as *mut _), &lanes, &desk, &link, &hand, &droid, &phone));
    }
}

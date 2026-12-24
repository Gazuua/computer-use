//! 폰과 엔진 사이의 중계. 보통 권한으로 돌고 스스로는 아무것도 승인하지 못한다.
//! 밖에서는 `tailscale serve`로만 닿고, 여기서는 이 PC(127.0.0.1)에서 온 것만 받는다.
#![windows_subsystem = "windows"]
use pc_engine::phone::Phone;
use pc_engine::proto::{Request as Ask, Response as Answer};
use pc_engine::sheets;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Request, Response, Server};

#[derive(Serialize, Deserialize, Clone)]
struct Config {
    port: u16,
    /// 받아 줄 주소 (이름:포트). 다른 이름으로 오면 거절한다
    host: String,
    /// 받아 줄 Tailscale 로그인
    login: String,
}

const MAX_BODY: u64 = 64 * 1024;
/// 폰이 찍은 화면까지
const MAX_SHOT: u64 = 6 * 1024 * 1024;
const MAX_WAIT: u64 = 600;

fn engine(req: &Ask) -> Result<Answer, String> { engine_raw(req).map(|(a, _)| a) }

/// 원격 화면의 그림과 입력은 잠긴 채로 지나간다. 여기서는 풀 수 없다.
fn engine_raw(req: &Ask) -> Result<(Answer, Vec<u8>), String> {
    let name = std::env::var("PC_PIPE").unwrap_or(pc_engine::PIPE.into());
    let mut tries = 0;
    let mut f = loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(&name) {
            Ok(f) => break f,
            Err(e) if e.raw_os_error() == Some(231) && tries < 100 => { tries += 1; std::thread::sleep(Duration::from_millis(20)); }
            Err(_) => return Err("엔진이 꺼져 있음".into()),
        }
    };
    let mut line = serde_json::to_vec(req).map_err(|e| e.to_string())?;
    line.push(b'\n');
    f.write_all(&line).map_err(|e| e.to_string())?;
    let mut head = String::new();
    let mut r = BufReader::new(f);
    r.read_line(&mut head).map_err(|e| e.to_string())?;
    let a: Answer = serde_json::from_str(&head).map_err(|_| "엔진이 답하지 않음")?;
    let mut b = vec![0; a.bytes];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok((a, b))
}

fn head(r: &Request, name: &str) -> Vec<String> {
    r.headers().iter().filter(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str().to_string()).collect()
}

/// tailscale serve가 붙이는 로그인이 본인인지. 0이면 통과.
fn check(c: &Config, r: &Request) -> u16 {
    if !r.remote_addr().is_some_and(|a| a.ip().is_loopback()) { return 403; }
    if head(r, "Host") != [c.host.as_str()] { return 421; }
    if !head(r, "Tailscale-Funnel-Request").is_empty() { return 403; }
    if c.login.is_empty() || head(r, "Tailscale-User-Login") != [c.login.as_str()] { return 403; }
    // 앱만 쓴다. 웹 페이지가 몰래 부르는 것은 막는다
    if r.url().starts_with("/api/") && (!head(r, "Origin").is_empty() || !head(r, "Sec-Fetch-Site").is_empty() || head(r, "X-Pc-Approve") != ["1"]) { return 403; }
    0
}

fn send(r: Request, code: u16, v: Value) {
    let h = Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap();
    let _ = r.respond(Response::from_string(v.to_string()).with_status_code(code).with_header(h));
}

/// 잠긴 답. 끝난 화면이면 410, 엔진이 꺼졌으면 503.
fn send_raw(r: Request, a: Result<(Answer, Vec<u8>), String>) {
    match a {
        Ok((a, b)) if a.ok => { let _ = r.respond(Response::from_data(b).with_header(Header::from_bytes("Content-Type", "application/octet-stream").unwrap())); }
        Ok((a, _)) => send(r, 410, json!({ "ok": false, "text": a.text })),
        Err(e) => send(r, 503, json!({ "ok": false, "text": e })),
    }
}

fn show(r: Request, v: Result<Value, String>) {
    match v { Ok(v) => send(r, 200, v), Err(e) => send(r, 400, json!({ "text": e })) }
}

fn word<'a>(url: &'a str, key: &str) -> &'a str {
    url.split_once('?').map(|(_, q)| q).unwrap_or("").split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key)).map(|(_, v)| v).unwrap_or("")
}

fn query(url: &str, key: &str) -> u64 { word(url, key).parse().unwrap_or(0) }

fn app_code(name: &str) -> u64 { pc_engine::phone_app(name).map_or(0, |a| a.0) }

/// 폰이 길게 걸어 두는 요청. 새 요청이 오면 앞의 것은 끝낸다.
fn poll(r: Request, turn: &AtomicU64) {
    let (since, wait) = (query(r.url(), "since"), query(r.url(), "wait").min(MAX_WAIT));
    let app = query(r.url(), "app");
    let me = turn.fetch_add(1, Ordering::SeqCst) + 1;
    let end = Instant::now() + Duration::from_secs(wait);
    // 앱이 엔진이 꺼진 줄 이미 알면, 켜질 때까지 붙잡아 둔다
    let known_down = query(r.url(), "down") == 1;
    loop {
        let left = end.saturating_duration_since(Instant::now()).as_secs();
        let b = match engine(&Ask::Board { since, wait: left.min(10), app }) {
            Ok(a) if a.ok => { let mut b: Value = serde_json::from_str(&a.text).unwrap_or_default(); b["app"] = app_code("app").into(); b["ctl"] = app_code("ctl").into(); b }
            _ if known_down && left > 0 && turn.load(Ordering::SeqCst) == me => { std::thread::sleep(Duration::from_secs(1)); continue; }
            _ => return send(r, 200, json!({ "rev": 0, "down": true })),
        };
        if b["rev"].as_u64() != Some(since) || left == 0 || turn.load(Ordering::SeqCst) != me { return send(r, 200, b); }
    }
}

fn handle(c: &Config, mut r: Request, turn: &AtomicU64) {
    let code = check(c, &r);
    if code != 0 { let _ = r.respond(Response::empty(code)); return; }
    let path = r.url().split('?').next().unwrap_or("").to_string();
    match (r.method().clone(), path.as_str()) {
        (Method::Get, "/api/poll") => poll(r, turn),
        (Method::Get, "/api/frame") => { let a = engine_raw(&Ask::Frame { code: word(r.url(), "code").into(), since: query(r.url(), "since") }); send_raw(r, a) }
        (Method::Get, "/" | "/app" | "/ctl") => match std::fs::File::open(pc_engine::relay_dir().join(if path == "/ctl" { "app/pc-phone.apk" } else { "app/pc-approve.apk" })) {
            Ok(f) => {
                let h = |k: &str, v: &str| Header::from_bytes(k, v).unwrap();
                // 나눠 보내면 크기가 빠져 앱이 얼마나 받았는지 모른다
                let _ = r.respond(Response::from_file(f).with_chunked_threshold(usize::MAX).with_header(h("Content-Type", "application/vnd.android.package-archive"))
                    .with_header(h("Content-Disposition", "attachment; filename=\"pc-approve.apk\"")));
            }
            Err(_) => { let _ = r.respond(Response::empty(404)); }
        },
        // 모아 둔 결과. 엔진이 꺼져 있어도 볼 수 있다
        (Method::Get, "/api/sheets") => show(r, sheets::list().map(|v| json!({ "sheets": v }))),
        (Method::Get, "/api/sheet") => { let id = query(r.url(), "id") as i64; show(r, sheets::read(id)) }
        (Method::Post, "/api/row") => { let (id, gone) = (query(r.url(), "id") as i64, query(r.url(), "gone") == 1); show(r, sheets::hide(id, gone).map(|_| json!({}))) }
        // 조작할 폰. 결과는 잠긴 채로 오고 답도 잠겨 있다
        (Method::Post, "/api/droid/next") => {
            let (sid, n, wait) = (word(r.url(), "sid").to_string(), query(r.url(), "n"), query(r.url(), "wait").min(MAX_WAIT));
            let mut body = vec![];
            let _ = r.as_reader().take(MAX_SHOT).read_to_end(&mut body);
            send_raw(r, engine_raw(&Ask::DroidNext { sid, n, data: pc_engine::phone::hex(&body), wait }));
        }
        (Method::Post, "/api/sign" | "/api/deny" | "/api/key" | "/api/hand" | "/api/open" | "/api/input" | "/api/droid/open") => {
            let mut body = vec![];
            let _ = r.as_reader().take(MAX_BODY).read_to_end(&mut body);
            let v: Value = serde_json::from_slice(&body).unwrap_or_default();
            let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
            // 등록을 청한 열쇠를 적어 둔다. 사용자가 폰의 여덟 자리를 불러 줘야 등록된다
            let note = |file: &str| Phone::new(&s("key"), &s("name")).and_then(|p| {
                let dir = pc_engine::relay_dir();
                std::fs::create_dir_all(&dir).ok()?;
                std::fs::write(dir.join(file), serde_json::to_vec(&p).ok()?).ok()?;
                Some(p.digits())
            });
            if path == "/api/droid/open" {
                return match engine(&Ask::DroidOpen { key: s("key"), eph: s("eph"), sig: s("sig") }) {
                    Ok(a) if a.ok => send(r, 200, serde_json::from_str(&a.text).unwrap_or_default()),
                    Ok(a) if a.text == pc_engine::droid::NEW => match note("droid.json") { Some(d) => send(r, 200, json!({ "new": true, "digits": d })), None => send(r, 400, json!({ "text": "열쇠가 아님" })) },
                    Ok(a) => send(r, 403, json!({ "text": a.text })),
                    Err(e) => send(r, 503, json!({ "text": e })),
                };
            }
            if path == "/api/key" {
                return match note("phone.json") { Some(d) => send(r, 200, json!({ "ok": true, "digits": d })), None => send(r, 400, json!({ "ok": false, "text": "열쇠가 아님" })) };
            }
            if path == "/api/input" { return send_raw(r, engine_raw(&Ask::Input { code: s("code"), n: v["n"].as_u64().unwrap_or(0), data: s("data") })); }
            let ask = match path.as_str() {
                "/api/sign" => Ask::Sign { code: s("code"), sig: s("sig") },
                "/api/hand" => Ask::Hand { target: None, what: String::new(), mine: true },
                "/api/open" => Ask::Open { code: s("code"), key: s("key"), sig: s("sig"), w: v["w"].as_f64().unwrap_or(0.0), h: v["h"].as_f64().unwrap_or(0.0) },
                "/api/deny" => Ask::Deny { code: s("code") },
                _ => { let _ = r.respond(Response::empty(404)); return; }
            };
            match engine(&ask) {
                Ok(a) => send(r, 200, json!({ "ok": a.ok, "text": a.text })),
                Err(e) => send(r, 503, json!({ "ok": false, "text": e })),
            }
        }
        _ => { let _ = r.respond(Response::empty(404)); }
    }
}

/// 이 PC의 tailnet 이름과 로그인을 읽어 설정 파일을 만든다.
fn setup(port: u16) -> Result<Config, String> {
    let exe = std::path::Path::new(&std::env::var("ProgramFiles").unwrap_or_default()).join("Tailscale/tailscale.exe");
    let o = std::process::Command::new(exe).args(["status", "--json"]).output().map_err(|e| format!("Tailscale을 못 부름: {e}"))?;
    let v: Value = serde_json::from_slice(&o.stdout).map_err(|_| "Tailscale 상태를 못 읽음")?;
    let host = v["Self"]["DNSName"].as_str().unwrap_or("").trim_end_matches('.').to_lowercase();
    let user = v["Self"]["UserID"].as_u64().map(|n| n.to_string()).unwrap_or_default();
    let login = v["User"][&user]["LoginName"].as_str().unwrap_or("").to_string();
    if host.is_empty() || login.is_empty() { return Err("Tailscale에 로그인돼 있지 않음".into()); }
    let c = Config { port, host: format!("{host}:{port}"), login };
    let dir = pc_engine::relay_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("config.json"), serde_json::to_vec_pretty(&c).unwrap()).map_err(|e| e.to_string())?;
    Ok(c)
}

fn main() -> Result<(), String> {
    let dir = pc_engine::relay_dir();
    if std::env::args().any(|a| a == "--setup") { return setup(7940).map(|_| ()); }
    let c: Config = match std::fs::read(dir.join("config.json")) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("config.json 오류: {e}"))?,
        Err(_) => setup(7940)?,
    };
    let open = |port| Server::http(("127.0.0.1", port)).map_err(|e| format!("{port}번을 열 수 없음: {e}"));
    let mut server = open(c.port)?;
    let (c, turn) = (Arc::new(c), Arc::new(AtomicU64::new(0)));
    loop {
        for r in server.incoming_requests() {
            let (c, turn) = (c.clone(), turn.clone());
            std::thread::spawn(move || handle(&c, r, &turn));
        }
        // 접속 하나를 받다 실패해도 여기로 온다. 그대로 끝내면 다음에 로그인할 때까지 폰이 끊긴다
        server = loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if let Ok(s) = open(c.port) { break s; }
        };
    }
}

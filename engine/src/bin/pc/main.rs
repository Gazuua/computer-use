//! 엔진에 일을 시키는 명령줄. `pc mcp`로 켜면 같은 일을 MCP로 받는다. 모르는 이름은 저장한 명령과 `commands/`에서 찾는다.
mod cmds;
mod film;
mod mcp;

use pc_engine::clock;
use pc_engine::proto::{Ask, Request, Response};
use pc_engine::saved::Saved;
use pc_engine::sheets;
use std::io::{BufRead, BufReader, Read, Write};

const HELP: &str = "\
pc look                      열린 창과 크롬 탭 목록
pc look <창> [--find 글자] [--all]
pc do '<단계 JSON 배열>'      '-'를 주면 표준 입력에서 읽음
pc approve <번호> \"사용자가 한 말\"   승인을 기다리는 동작을 한 번 실행
pc wait <번호>               폰에서 승인할 때까지 기다렸다가 결과를 받음
pc wait phone                사용자가 폰을 다 쓸 때까지 기다림 (폰의 「폰 쓰기」)
pc hand <창> \"할 일\"        로그인·캡차·인증처럼 사용자가 직접 할 일을 폰의 원격 화면으로 넘김
pc shot <창> [파일.png]
pc save                      최근에 해낸 단계를 다시 쓸 수 있는 모양으로 보여 줌
pc save <이름> [파일|-]      그 단계들을 명령으로 저장 ({\"about\", \"args\", \"steps\"} JSON). 파일이 없으면 지금 내용을 보여 줌.
                             그 앱을 look하면 함께 나옴. 60일 안 쓰면 이름만 나옴. steps를 비워 저장하면 치움
pc app [ctl]                 폰에 승인 앱(ctl이면 폰 조작 앱)의 새 버전을 받게 함. 설치 창의 「업데이트」는 사용자가 누름
pc when                      정해진 시각에 스스로 할 일과 마지막 결과
pc when <이름> [1일] 08:00 <저장한 명령>…    매일(날짜를 적으면 매월) 그 시각에 차례로. 폰의 일은 잠금이 풀리고 홈 화면이 보일 때 시작
pc when <이름> [1일] 08:00 --ask <저장한 명령>…   그 시각에 폰으로 묻고 승인하면 바로 시작
pc when <이름> [1일] 08:00 --say \"글\"       돌리지 않고 폰에 알리기만. pc when <이름> off로 치움
pc film                      일정이 돌린 명령마다 남긴 화면 (7일)
pc film <명령> [줄]…         가장 최근 것의 화면마다 그 줄이 보였는지. 줄이 없으면 지금 저장된 명령의 줄 모두. 명령을 고친 뒤 맞는지 볼 때
pc film <명령> 083015        그때의 화면에서 읽은 것
pc sheet                     모아 둔 결과의 표 목록. 사용자는 폰 승인 앱의 「결과」에서 봄
pc sheet <표> [파일|-]       표에 줄을 더함 ({\"cols\":[\"상품\",\"가격\"],\"rows\":[[\"물\",900]]}). 파일이 없으면 내용을 보여 줌. pc sheet <표> off로 치움
pc html <요소> [몇 겹 바깥]   크롬 탭 속 요소의 HTML. 사이트에 맞춰 확장을 고칠 때 봄
pc reload                    고친 크롬 확장을 다시 읽음
pc mcp                       MCP 서버로 켜짐 (Claude가 켬)
pc stop                      정지. 정지 단축키로만 풀림
pc status

<창>은 w번호, 앱 이름, 제목 일부 중 하나. 크롬 탭은 t번호, 제목이나 주소 일부. 휴대폰은 phone.
단계: click double right hover scroll(amount) drag(to) / set(text) type(into) key
      focus open close wait wait_for stop sum dial / 좌표를 쓸 때는 in
번호 대신 look에 보이는 줄로도 가리킴: button \"전송\" / item \"홍길동, *\" / edit = \"\" / button \"닫기\" #2/3
    창은 앱 \"제목\". 나타날 때까지 기다리고, 하나로 정해지지 않으면 멈춤
    unless: 이 줄이 이미 보이면 건너뜀 / if: 이 줄이 보일 때만 / wait_for: 여럿 적으면 하나라도, else: 안 나타나면 이 말로 멈춤 / stop: if가 맞으면 이 말을 남기고 거기서 끝냄(실패 아님) / close에 \"new\":true: 이번에 새로 뜬 것만 닫음
되풀이: {\"repeat\":[단계], \"until\":\"끝낼 줄\", \"clear\":\"닫을 단추\", \"on\":\"이 화면에서만\", \"max\":10}
    폰의 목록은 \"each\":\"text \\\"*원\\\"\"를 더하면 하나씩 들어갔다 나옴. beside(옆에 이것이 있는 것만) except(이것은 빼고)
    below와 within(이 줄 아래, 화면 높이의 % 안에 있는 것만) via(목록을 벗어났을 때 다시 들어가는 단계. 저마다 if)
    not_on(이 줄이 보이면 on이 보여도 그 화면이 아님)
금액(폰만): {\"sum\":\"text \\\"+*원\\\"\", \"beside\":\"옆의 줄\", \"until\":\"이 줄 위까지만\", \"max\":5000, \"else\":\"0이면 이 말을 남기고 끝냄\"}으로 더해 기억하고
    {\"dial\":true}로 화면의 숫자판에 누름. 화면에 그 금액이 안 나오면 멈춤
탭: open에 주소를 주면 탭을 뒤에 엶(in을 주면 그 탭에서). 뒤에 있는 탭도 그대로 다룸
    key alt+left(뒤로) f5 ctrl+w(닫기) / \"mouse\":true면 앞에 두고 진짜 마우스·키보드로 (앱도 같음)
    예/아니요를 묻는 페이지는 뒤에 있으면 크롬이 아니요로 넘기므로 먼저 focus
폰: open에 앱 이름이나 주소, in은 phone / key back home recents notifications enter backspace
    close에 앱 이름과 in phone이면 그 앱을 닫음. {\"close\":\"phone\",\"new\":true}는 이번에 새로 뜬 앱을 모두 닫음
    right는 길게 누르기, drag는 밀기, scroll 3이 한 화면쯤, click과 drag에 \"off\":[0,27]이면 그 글에서 화면의 가로 0% 세로 27% 떨어진 자리, drag에 \"by\":[-60,0]이면 왼쪽으로 60%, \"mouse\":true면 손가락으로 누름
글자를 안 알려 주는 창과 폰 앱은 사진에서 읽음([사진에서 읽음]). 이름 없는 아이콘은 click이나 hover에 \"as\":\"알림\"을 붙여 이름을 기억시킴
앱도 뒤에 둔 채 조작함. 못 하는 단계만 사용자의 손이 멎기를 기다려 앞에서 하고 쓰던 창을 돌려놓음
예: pc do '[{\"type\":\"안녕\",\"into\":\"e3\"},{\"key\":\"ctrl+s\"}]'";

fn fail(m: impl std::fmt::Display) -> ! {
    eprintln!("{m}");
    std::process::exit(1)
}

fn connect() -> Result<std::fs::File, String> {
    let name = std::env::var("PC_PIPE").unwrap_or(pc_engine::PIPE.into());
    for _ in 0..100 {
        match std::fs::OpenOptions::new().read(true).write(true).open(&name) {
            Ok(f) => return Ok(f),
            Err(e) if e.raw_os_error() == Some(231) => std::thread::sleep(std::time::Duration::from_millis(20)),
            Err(e) if e.raw_os_error() == Some(2) => return Err("엔진이 꺼져 있음".into()),
            Err(e) => return Err(format!("엔진에 연결 못 함: {e}")),
        }
    }
    Err("엔진이 바쁨".into())
}

/// 추가 기능이 가릴 수 없는 이름
const OWN: [&str; 17] = ["film", "sheet", "app", "when", "look", "do", "approve", "wait", "hand", "shot", "html", "reload", "mcp", "stop", "status", "save", "help"];

/// 저장한 명령을 그대로 다시 한다. 잘되면 짧게, 멈추면 어디서 왜 멈췄는지까지 돌려준다.
fn replay(name: &str, args: &[String]) -> Option<Result<String, String>> {
    let file = cmds::saved_file(name)?;
    let t = std::time::Instant::now();
    Some(Saved::load(&file).and_then(|s| s.fill(name, args)).and_then(|steps| send(&Request::Do { steps, brief: true })).and_then(|(r, _)| {
        pc_engine::saved::note(name, t.elapsed().as_secs_f64(), r.ok, &r.text);
        if !r.ok {
            let (all, bad) = sheets::stops_since(name, pc_engine::saved::made(&file));
            return Err(if bad > 1 { format!("{}\n고친 뒤로 {all}번 가운데 {bad}번 멈춤. 이어서 끝내고 고쳐 저장하세요", r.text) } else { r.text });
        }
        // 결과를 이어서 읽을 수 있게 어느 탭에서 끝났는지
        let end = pc_engine::saved::last_tab(&r.text).map(|l| format!("\n{l}")).unwrap_or_default();
        Ok(format!("{name}: 됨 ({:.1}초){end}", t.elapsed().as_secs_f64()))
    }))
}

/// 저장하거나, 저장할 거리를 보여 준다.
fn save(name: Option<&str>, body: Option<Saved>) -> Result<String, String> {
    match (name, body) {
        (None, _) => send(&Request::Recent).and_then(|(r, _)| if r.ok { Ok(r.text) } else { Err(r.text) }),
        (Some(n), None) => cmds::saved_file(n).ok_or_else(|| format!("저장한 명령이 없음: {n}")).and_then(|f| std::fs::read_to_string(f).map_err(|e| e.to_string())),
        (Some(n), Some(s)) if s.steps.is_empty() => Saved::remove(n).map(|_| format!("치움: {n} (되살리려면 {n}.bak을 {n}.json으로)")),
        (Some(n), Some(s)) => {
            if OWN.contains(&n) || cmds::dir().is_some_and(|d| d.join(format!("{n}.py")).exists()) { return Err(format!("이미 쓰는 이름: {n}")); }
            let had = cmds::saved_file(n).is_some();
            let mut t = s.save(n).map(|f| format!("{}: {} -> {}", if had { "고쳐 저장함" } else { "저장함" }, s.usage(n), f.display()))?;
            let near = cmds::beside(n, &s.places());
            if !had && !near.is_empty() { t += &format!("\n같은 곳의 다른 명령. 하는 일이 겹치면 하나로 합치세요 (치울 때는 steps를 비워 저장):\n- {}", near.join("\n- ")); }
            Ok(t)
        }
    }
}

/// 정해진 시각에 할 일을 보거나 정한다.
fn when(a: &[String]) -> Result<String, String> {
    let mut all = clock::plans()?;
    let Some(name) = a.first() else {
        let ran = clock::ran();
        let v: Vec<String> = all.iter().map(|(n, p)| format!("{n}: {}{}", p.text(), ran.get(n).map(|r| format!("\n  {} {}", r.day, r.text)).unwrap_or_default())).collect();
        return Ok(if v.is_empty() { "정해 둔 것이 없음".into() } else { v.join("\n") });
    };
    if a.get(1).is_some_and(|x| x == "off") {
        all.remove(name).ok_or_else(|| format!("그런 것이 없음: {name}"))?;
        return clock::keep(&all).map(|_| format!("치움: {name}"));
    }
    let day = a.get(1).and_then(|d| d.strip_suffix('일')).map(|d| d.parse().map_err(|_| format!("날짜가 아님: {d}일"))).transpose()?;
    let rest = a.get(1 + day.is_some() as usize..).unwrap_or_default();
    let (at, rest) = rest.split_first().ok_or("시각이 필요함. 예: pc when 아침 08:00 명령")?;
    let say = rest.first().is_some_and(|x| x == "--say");
    let ask = rest.first().is_some_and(|x| x == "--ask");
    let rest = &rest[ask as usize..];
    let p = clock::Plan { at: at.clone(), day, ask, since: clock::now(), run: if say { vec![] } else { rest.to_vec() }, say: if say { rest[1..].join(" ") } else { String::new() } };
    p.check()?;
    let t = format!("{name}: {}", p.text());
    all.insert(name.clone(), p);
    clock::keep(&all).map(|_| t)
}

/// 모은 결과를 표에 더하거나, 표를 글로 보여 준다.
fn sheet(name: Option<&str>, more: Option<sheets::More>) -> Result<String, String> {
    let cell = |v: &serde_json::Value| v.as_str().map(str::to_string).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() });
    let list = |v: &serde_json::Value| v.as_array().into_iter().flatten().map(cell).collect::<Vec<_>>().join(" | ");
    match (name, more) {
        (Some(n), Some(m)) => sheets::add(n, m).map(|all| format!("{n}: 이제 {all}줄")),
        (Some(n), None) => {
            let v = sheets::read_name(n)?;
            let rows = v["rows"].as_array().into_iter().flatten().map(|r| format!("{} | {}", cell(&r["when"]), list(&r["v"])));
            Ok(std::iter::once(format!("넣은 때 | {}", list(&v["cols"]))).chain(rows).collect::<Vec<_>>().join("\n"))
        }
        (None, _) => {
            let v: Vec<String> = sheets::list()?.as_array().into_iter().flatten().map(|s| format!("{}: {}줄", cell(&s["name"]), s["n"])).collect();
            Ok(if v.is_empty() { "모아 둔 표가 없음".into() } else { v.join("\n") })
        }
    }
}

/// 파일이나 표준 입력(`-`)의 JSON.
fn json_from<T: serde::de::DeserializeOwned>(f: &str) -> Result<T, String> {
    let mut t = String::new();
    let r = if f == "-" { std::io::stdin().read_to_string(&mut t).map(|_| t) } else { std::fs::read_to_string(f) };
    r.map_err(|e| format!("{f}: {e}")).and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|e| format!("형식 오류: {e}")))
}

/// 이것을 부른 Claude Code 세션. 없으면 엔진이 누가 켰는지 거슬러 올라가 찾는다.
fn who() -> String { ["PC_WHO", "CLAUDE_PID"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_default() }

/// 엔진에 한 번 묻고 답을 받는다. 그림이 있으면 뒤에 따라온다.
fn send(req: &Request) -> Result<(Response, Vec<u8>), String> {
    let mut f = connect()?;
    let mut line = serde_json::to_vec(&Ask { who: who(), req: req.clone() }).map_err(|e| e.to_string())?;
    line.push(b'\n');
    f.write_all(&line).map_err(|e| e.to_string())?;
    let mut r = BufReader::new(f);
    let mut head = String::new();
    if r.read_line(&mut head).is_err() || head.is_empty() { return Err("엔진이 답하지 않음".into()); }
    let res: Response = serde_json::from_str(&head).map_err(|e| format!("답을 읽을 수 없음: {e}"))?;
    let mut b = vec![0; res.bytes];
    r.read_exact(&mut b).map_err(|e| format!("그림을 받지 못함: {e}"))?;
    Ok((res, b))
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("mcp") { return mcp::serve(); }
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    if let Some(n) = a.first().filter(|n| !OWN.contains(&n.as_str())) {
        if let Some(r) = replay(n, &a[1..]) { return match r { Ok(t) => println!("{t}"), Err(e) => fail(e) }; }
        if let Some(r) = cmds::run(n, &a[1..]) { std::process::exit(r.unwrap_or_else(|e| fail(e)) as i32) }
    }
    if a.first().is_some_and(|n| n == "when") { return match when(&a[1..]) { Ok(t) => println!("{t}"), Err(e) => fail(e) }; }
    if a.first().is_some_and(|n| n == "film") { return match film::film(&a[1..]) { Ok(t) => println!("{t}"), Err(e) => fail(e) }; }
    if a.first().is_some_and(|n| n == "save") {
        let body = a.get(2).map(|f| json_from(f).unwrap_or_else(|e| fail(e)));
        return match save(a.get(1).map(String::as_str), body) { Ok(t) => println!("{t}"), Err(e) => fail(e) };
    }
    if a.first().is_some_and(|n| n == "sheet") {
        let name = a.get(1).map(String::as_str);
        let r = match (name, a.get(2).map(String::as_str)) {
            (Some(n), Some("off")) => sheets::remove(n).map(|_| format!("치움: {n}")),
            (_, f) => sheet(name, f.map(|f| json_from(f).unwrap_or_else(|e| fail(e)))),
        };
        return match r { Ok(t) => println!("{t}"), Err(e) => fail(e) };
    }
    let mut take = |flag: &str, value: bool| -> Option<String> {
        let i = a.iter().position(|x| x == flag)?;
        a.remove(i);
        if value { if i < a.len() { Some(a.remove(i)) } else { fail(format!("{flag} 뒤에 값이 필요함")) } } else { Some(String::new()) }
    };
    let (find, all) = (take("--find", true), take("--all", false).is_some());
    let get = |i: usize| a.get(i).cloned();
    let mut file = None;
    let req = match a.first().map(String::as_str) {
        Some("look") => Request::Look { window: get(1), all, find },
        Some("do") => {
            let mut src = get(1).unwrap_or("-".into());
            if src == "-" {
                src.clear();
                if let Err(e) = std::io::stdin().read_to_string(&mut src) { fail(e) }
            }
            match serde_json::from_str(src.trim_start_matches('\u{feff}')) {
                Ok(steps) => Request::Do { steps, brief: false },
                Err(e) => fail(format!("단계 형식 오류: {e}")),
            }
        }
        Some("shot") => {
            file = Some(get(2).unwrap_or(if matches!(get(1).as_deref(), Some("phone" | "폰")) { "shot.jpg" } else { "shot.png" }.into()));
            Request::Shot { window: get(1).unwrap_or_else(|| fail("어느 창인지 적으세요")), max: None }
        }
        Some("approve") => Request::Approve {
            code: get(1).unwrap_or_else(|| fail("승인 번호가 필요함")),
            note: a.get(2..).unwrap_or_default().join(" "),
        },
        Some("wait") => Request::Wait {
            code: get(1).unwrap_or_else(|| fail("승인 번호가 필요함")),
            secs: get(2).and_then(|s| s.parse().ok()).unwrap_or(0),
        },
        Some("hand") => Request::Hand {
            target: Some(get(1).unwrap_or_else(|| fail("어느 창이나 탭인지 적으세요"))),
            what: a.get(2..).unwrap_or_default().join(" "), mine: false,
        },
        Some("html") => Request::Html { target: get(1).unwrap_or_else(|| fail("요소 번호가 필요함")), up: get(2).and_then(|s| s.parse().ok()).unwrap_or(0) },
        Some("reload") => Request::Reload,
        Some("stop") => Request::Stop,
        Some("status") => Request::Status,
        Some("app") => Request::Fetch { what: get(1).unwrap_or_else(|| "app".into()) },
        x => {
            if let Some(x) = x.filter(|x| !x.contains("help") && *x != "-h") { fail(format!("모르는 명령: {x}. pc 만 치면 사용법")) }
            println!("{HELP}");
            let more = cmds::list();
            if !more.is_empty() { println!("\n추가 기능 ({})", cmds::dir().unwrap_or_default().display()); }
            for c in more.iter().filter(|c| !c.old()) { println!("pc {:<10} {}", c.name, c.about); }
            let old: Vec<&str> = more.iter().filter(|c| c.old()).map(|c| c.name.as_str()).collect();
            if !old.is_empty() { println!("오래 안 쓴 것: {}", old.join(" · ")); }
            return;
        }
    };
    let (res, png) = send(&req).unwrap_or_else(|e| fail(e));
    if let Some(path) = file.filter(|_| res.ok) {
        if let Err(e) = std::fs::write(&path, &png) { fail(format!("저장 실패: {e}")) }
        println!("{} -> {path}", res.text);
        return;
    }
    if !res.ok { fail(res.text) }
    println!("{}", res.text);
    if let Request::Look { window: Some(_), .. } = &req && let Some((_, l)) = res.text.lines().next().and_then(cmds::hint) { println!("{l}"); }
}

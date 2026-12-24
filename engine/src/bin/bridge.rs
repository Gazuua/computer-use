//! 크롬이 켜는 작은 프로그램. 확장의 말(Native Messaging)과 엔진의 파이프를 잇기만 한다.
#![windows_subsystem = "windows"]
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::channel;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (tx, rx) = channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let mut len = [0; 4];
        while stdin.read_exact(&mut len).is_ok() {
            let mut m = vec![0; u32::from_le_bytes(len) as usize];
            if stdin.read_exact(&mut m).is_err() || tx.send(m).is_err() { break; }
        }
        // 크롬이나 확장이 꺼졌다
        std::process::exit(0);
    });
    let name = std::env::var("PC_PIPE").unwrap_or(pc_engine::PIPE.into());
    let mut tries = 0;
    let mut pipe = loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(&name) {
            Ok(f) => break f,
            Err(e) if e.raw_os_error() == Some(231) && tries < 100 => { tries += 1; std::thread::sleep(std::time::Duration::from_millis(20)); }
            // 엔진이 꺼져 있다. 확장이 조금 뒤 다시 켠다
            Err(e) => return Err(e.into()),
        }
    };
    pipe.write_all(b"{\"cmd\":\"bridge\"}\n")?;
    let mut from = BufReader::new(pipe.try_clone()?);
    let mut line = String::new();
    // 물음 하나에 답 하나. 한 파이프에서 읽기와 쓰기가 겹치지 않는다
    while { line.clear(); from.read_line(&mut line)? > 0 } {
        let m = line.trim_end().as_bytes();
        let mut out = std::io::stdout().lock();
        out.write_all(&(m.len() as u32).to_le_bytes())?;
        out.write_all(m)?;
        out.flush()?;
        // 엔진은 40초면 포기한다. 답이 영영 안 오면 끝내야 확장이 다시 붙는다
        let mut answer = rx.recv_timeout(std::time::Duration::from_secs(60))?;
        answer.push(b'\n');
        pipe.write_all(&answer)?;
    }
    Ok(())
}

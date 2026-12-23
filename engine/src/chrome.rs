//! 크롬 확장과의 연결. 크롬이 켠 pc-bridge가 파이프를 하나 물고 있고, 엔진이 그 위로 일을 하나씩 보낸다.
use serde_json::{Value, json};
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::PeekNamedPipe;

#[derive(Default)]
pub struct Link { pipe: Mutex<Option<File>>, count: AtomicU64 }

const DOWN: &str = "크롬 확장이 연결돼 있지 않음. 크롬이 켜져 있고 「PC 조작」 확장이 켜져 있는지 보세요";

/// 읽을 것이 몇 바이트 와 있는지. 상대가 끊었으면 None.
fn ready(f: &File) -> Option<u32> {
    let mut n = 0;
    unsafe { PeekNamedPipe(HANDLE(f.as_raw_handle()), None, 0, None, Some(&mut n), None) }.ok().map(|_| n)
}

impl Link {
    /// 새로 붙은 쪽을 쓴다. 크롬이나 확장을 다시 켜면 앞의 연결은 버린다.
    pub fn attach(&self, f: File) {
        *self.pipe.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// 확장을 다시 읽게 하고 새로 붙을 때까지 기다린다.
    pub fn reload(&self) -> Result<String, String> {
        let v = self.call("reload", json!({}), Duration::from_secs(5))?;
        *self.pipe.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(100));
            if self.up() { return Ok(format!("확장을 다시 읽음 ({})", v.as_str().unwrap_or(""))); }
        }
        Err("확장이 다시 붙지 않음. 크롬의 확장 프로그램 페이지를 보세요".into())
    }

    /// 일하는 중이면 기다리지 않고 연결된 것으로 본다.
    pub fn up(&self) -> bool {
        let Ok(mut p) = self.pipe.try_lock() else { return true };
        if p.as_ref().is_some_and(|f| ready(f).is_none()) { *p = None; }
        p.is_some()
    }

    pub fn call(&self, op: &str, mut args: Value, limit: Duration) -> Result<Value, String> {
        let mut p = self.pipe.lock().unwrap_or_else(|e| e.into_inner());
        let f = p.as_mut().ok_or(DOWN)?;
        let id = self.count.fetch_add(1, Ordering::Relaxed) + 1;
        args["id"] = json!(id);
        args["op"] = json!(op);
        match talk(f, id, &args, limit) {
            Ok(mut v) => {
                if v["ok"] == true { Ok(v["value"].take()) } else { Err(v["error"].as_str().unwrap_or("크롬 확장의 답이 이상함").to_string()) }
            }
            // 여기까지 왔으면 줄이 어긋났을 수 있다. 끊으면 확장이 새로 붙는다
            Err(e) => { *p = None; Err(e) }
        }
    }
}

fn talk(f: &mut File, id: u64, msg: &Value, limit: Duration) -> Result<Value, String> {
    let gone = |_| DOWN.to_string();
    f.write_all(format!("{msg}\n").as_bytes()).map_err(gone)?;
    let (t, mut got, mut buf) = (Instant::now(), Vec::new(), vec![0; 1 << 16]);
    loop {
        match ready(f) {
            None => return Err(DOWN.into()),
            Some(0) if t.elapsed() > limit => return Err("크롬 확장이 답하지 않음".into()),
            Some(0) => { std::thread::sleep(Duration::from_millis(1)); continue; }
            Some(_) => {}
        }
        let n = f.read(&mut buf).map_err(gone)?;
        got.extend_from_slice(&buf[..n]);
        while let Some(end) = got.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = got.drain(..=end).collect();
            let v: Value = serde_json::from_slice(&line).map_err(|e| format!("크롬 확장의 답을 읽지 못함: {e}"))?;
            if v["id"] == id { return Ok(v); }
        }
    }
}

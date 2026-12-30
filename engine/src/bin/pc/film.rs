//! 일정이 돌린 명령이 본 화면을 다시 보기. 고친 명령의 줄이 그 화면들에서 보이는지를 다음 날까지 기다리지 않고 안다.
use crate::cmds;
use pc_engine::clock::{ANSWER, STUCK, runs_dir};
use pc_engine::pick::Pick;
use pc_engine::saved::Saved;
use pc_engine::worker::Still;
use std::path::Path;

/// 한꺼번에 읽는 화면의 수
const HANDS: usize = 4;

/// 폴더 이름 `2026-01-31_0800_명령_1`에서 명령의 이름.
fn command(run: &str) -> Option<&str> { run.get(16..)?.trim_end_matches(STUCK).rsplit_once('_').map(|(n, _)| n) }

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|f| f.file_name().into_string().ok()).collect();
    v.sort();
    v
}

fn shots(dir: &Path) -> Vec<String> { names(dir).iter().filter_map(|f| f.strip_suffix(".jpg").map(str::to_string)).collect() }

/// 보인 화면들을 잇달은 것끼리 묶어서.
fn spans(all: &[String], on: &[bool]) -> String {
    let (mut out, mut i) = (vec![], 0);
    while i < all.len() {
        if !on[i] { i += 1; continue; }
        let from = i;
        while i + 1 < all.len() && on[i + 1] { i += 1; }
        out.push(if from == i { all[i].clone() } else { format!("{}~{}", all[from], all[i]) });
        i += 1;
    }
    if out.is_empty() { "안 보임".into() } else { out.join(" ") }
}

pub fn film(a: &[String]) -> Result<String, String> {
    let all = runs_dir();
    let runs: Vec<String> = names(&all).into_iter().filter(|r| command(r).is_some() && all.join(r).is_dir()).collect();
    let Some(name) = a.first() else {
        let v: Vec<String> = runs.iter().map(|r| format!("{r}  {}장", shots(&all.join(r)).len())).collect();
        return Ok(if v.is_empty() { "남긴 화면이 없음".into() } else { format!("{}\n{}", all.display(), v.join("\n")) });
    };
    // 폴더 이름을 그대로 주면 그때의 것
    let run = runs.iter().rfind(|r| *r == name || command(r) == Some(name)).ok_or_else(|| format!("{name}: 남긴 화면이 없음"))?;
    let (dir, own) = (all.join(run), command(run).unwrap_or_default());
    let answer = std::fs::read_to_string(dir.join(ANSWER)).unwrap_or_default();
    let app = answer.lines().next().unwrap_or("");
    let read = |s: &str| std::fs::read(dir.join(format!("{s}.jpg"))).map_err(|e| format!("{s}: {e}")).and_then(|b| Still::read(&b, app));
    let shots = shots(&dir);
    if let Some(s) = a.get(1).filter(|s| shots.contains(s)) { return Ok(format!("{run} {s}\n{}", read(s)?.lines().join("\n"))); }
    let lines = if a.len() > 1 { a[1..].to_vec() } else { cmds::saved_file(own).ok_or_else(|| format!("저장한 명령이 없음: {own}")).and_then(|f| Saved::load(&f))?.lines() };
    let picks = lines.iter().map(|l| Pick::parse(l).filter(Pick::is_element).ok_or_else(|| format!("look에 보이는 줄이나 화면의 때를 적으세요: {l}"))).collect::<Result<Vec<_>, _>>()?;
    let part = shots.len().div_ceil(HANDS).max(1);
    let seen: Vec<Vec<bool>> = std::thread::scope(|t| {
        let hands: Vec<_> = shots.chunks(part).map(|c| t.spawn(|| c.iter().map(|s| read(s).map(|v| picks.iter().map(|p| v.shows(p)).collect())).collect::<Result<Vec<Vec<bool>>, String>>())).collect();
        hands.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("화면을 읽다 멈춤".into()))).collect::<Result<Vec<_>, _>>().map(|v| v.concat())
    })?;
    let rows = lines.iter().enumerate().map(|(i, l)| format!("{l}  {}", spans(&shots, &seen.iter().map(|s| s[i]).collect::<Vec<_>>())));
    Ok(std::iter::once(format!("{} · {}장", dir.display(), shots.len())).chain(rows).collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_and_spans() {
        assert_eq!(command("2026-01-31_0800_물_주기_1"), Some("물_주기"));
        assert_eq!(command("2026-01-31_0800_물_2_막힘"), Some("물"));
        assert_eq!(command("메모"), None);
        let all: Vec<String> = ["a", "b", "c", "d"].map(String::from).into();
        assert_eq!(spans(&all, &[true, true, false, true]), "a~b d");
        assert_eq!(spans(&all, &[false; 4]), "안 보임");
    }
}

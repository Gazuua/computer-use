//! 모은 결과를 쌓아 두는 표. 이 PC의 SQLite 파일 하나에만 있고, 폰의 승인 앱이 중계를 거쳐 읽는다.
//! 지운 것은 표시만 해 두고 남긴다.
use crate::saved;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// 엔진이 정해진 시각에 한 일을 적는 표
pub const RUNS: &str = "루틴";
/// 저장한 명령을 돌릴 때마다 한 줄씩 적는 표. 첫 칸이 명령, 둘째 칸이 상태
pub const LOG: &str = "명령 기록";
/// 한 번에 보여 주는 줄 수. 새것부터
const SHOWN: u32 = 1000;
const MAX_ROWS: usize = 1000;
const MAX_COLS: usize = 20;
const MAX_TEXT: usize = 2000;

/// 넣을 것. 칸은 `cols`의 차례대로. 있는 표에 같은 칸으로 넣을 때는 `cols`를 빼도 된다.
#[derive(Deserialize, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct More { pub cols: Vec<String>, pub rows: Vec<Vec<Value>> }

fn e(x: rusqlite::Error) -> String { format!("표를 못 씀: {x}") }

fn open() -> Result<Connection, String> {
    let _ = std::fs::create_dir_all(saved::dir());
    open_at(&saved::dir().join("_sheets.db"))
}

fn open_at(file: &Path) -> Result<Connection, String> {
    let c = Connection::open(file).map_err(e)?;
    // pc · 엔진 · 중계가 함께 쓴다
    c.busy_timeout(std::time::Duration::from_secs(5)).map_err(e)?;
    c.execute_batch("
        CREATE TABLE IF NOT EXISTS sheets(id INTEGER PRIMARY KEY, name TEXT NOT NULL, cols TEXT NOT NULL, gone INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS rows(id INTEGER PRIMARY KEY, sheet INTEGER NOT NULL, at INTEGER NOT NULL, cells TEXT NOT NULL, gone INTEGER NOT NULL DEFAULT 0);
        CREATE INDEX IF NOT EXISTS rows_of ON rows(sheet, gone, id);").map_err(e)?;
    Ok(c)
}

fn now() -> i64 { crate::desk::now_ms() as i64 }

fn plain(s: &str, max: usize) -> bool { !s.trim().is_empty() && s.chars().count() <= max && !s.contains(char::is_control) }

/// 칸 이름과 그 표의 번호.
fn find(c: &Connection, name: &str) -> Result<Option<(i64, Vec<String>)>, String> {
    let r = c.query_row("SELECT id, cols FROM sheets WHERE name = ?1 AND gone = 0", [name], |r| Ok((r.get(0)?, r.get::<_, String>(1)?))).optional().map_err(e)?;
    Ok(r.map(|(id, cols)| (id, serde_json::from_str(&cols).unwrap_or_default())))
}

fn put(c: &mut Connection, name: &str, more: More) -> Result<usize, String> {
    if !plain(name, 40) { return Err("표 이름은 40자까지 한 줄로".into()); }
    if more.rows.is_empty() || more.rows.len() > MAX_ROWS { return Err(format!("rows는 1줄부터 {MAX_ROWS}줄까지")); }
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(e)?;
    let had = find(&t, name)?;
    let (id, mut cols) = had.clone().unwrap_or_default();
    let given = if more.cols.is_empty() { cols.clone() } else { more.cols };
    if given.is_empty() { return Err("새 표에는 cols가 필요함".into()); }
    if let Some(x) = given.iter().find(|x| !plain(x, 30)) { return Err(format!("칸 이름이 안 됨: {x}")); }
    if (1..given.len()).any(|i| given[..i].contains(&given[i])) { return Err("같은 칸 이름이 둘".into()); }
    // 새 칸은 뒤에 붙인다. 전에 넣은 줄은 그 칸이 빈다
    for g in &given { if !cols.contains(g) { cols.push(g.clone()); } }
    if cols.len() > MAX_COLS { return Err(format!("칸은 {MAX_COLS}개까지")); }
    let id = if had.is_some() { id } else { t.execute("INSERT INTO sheets(name, cols) VALUES(?1, '')", [name]).map_err(e)?; t.last_insert_rowid() };
    t.execute("UPDATE sheets SET cols = ?2 WHERE id = ?1", params![id, json!(cols).to_string()]).map_err(e)?;
    let spot: Vec<usize> = given.iter().map(|g| cols.iter().position(|c| c == g).unwrap_or(0)).collect();
    for (n, row) in more.rows.iter().enumerate() {
        if row.len() > given.len() { return Err(format!("{}번째 줄의 칸이 더 많음", n + 1)); }
        let mut cells = vec![Value::Null; cols.len()];
        for (i, v) in row.iter().enumerate() {
            if v.is_array() || v.is_object() || v.as_str().is_some_and(|s| s.chars().count() > MAX_TEXT) { return Err(format!("{}번째 줄의 {}: 짧은 글이나 숫자만", n + 1, given[i])); }
            cells[spot[i]] = v.clone();
        }
        t.execute("INSERT INTO rows(sheet, at, cells) VALUES(?1, ?2, ?3)", params![id, now(), json!(cells).to_string()]).map_err(e)?;
    }
    let all: i64 = t.query_row("SELECT count(*) FROM rows WHERE sheet = ?1 AND gone = 0", [id], |r| r.get(0)).map_err(e)?;
    t.commit().map_err(e)?;
    Ok(all as usize)
}

/// 표 목록. 최근에 넣은 것부터.
fn names(c: &Connection) -> Result<Value, String> {
    let mut q = c.prepare("SELECT s.id, s.name, count(r.id), coalesce(max(r.at), 0) FROM sheets s LEFT JOIN rows r ON r.sheet = s.id AND r.gone = 0 WHERE s.gone = 0 GROUP BY s.id ORDER BY 4 DESC, 1 DESC").map_err(e)?;
    let v = q.query_map([], |r| Ok(json!({ "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "n": r.get::<_, i64>(2)?, "at": r.get::<_, i64>(3)? }))).map_err(e)?;
    v.collect::<Result<Vec<_>, _>>().map(Value::Array).map_err(e)
}

fn sheet(c: &Connection, id: i64) -> Result<Value, String> {
    let (name, cols): (String, String) = c.query_row("SELECT name, cols FROM sheets WHERE id = ?1 AND gone = 0", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(e)?.ok_or("없는 표")?;
    let mut q = c.prepare("SELECT id, at, cells, strftime('%Y-%m-%d %H:%M', at / 1000, 'unixepoch', 'localtime') FROM rows WHERE sheet = ?1 AND gone = 0 ORDER BY id DESC LIMIT ?2").map_err(e)?;
    let v = q.query_map(params![id, SHOWN], |r| Ok(json!({ "id": r.get::<_, i64>(0)?, "at": r.get::<_, i64>(1)?, "when": r.get::<_, String>(3)?, "v": serde_json::from_str::<Value>(&r.get::<_, String>(2)?).unwrap_or_default() }))).map_err(e)?;
    let rows = v.collect::<Result<Vec<_>, _>>().map_err(e)?;
    Ok(json!({ "id": id, "name": name, "cols": serde_json::from_str::<Value>(&cols).unwrap_or_default(), "rows": rows }))
}

/// 넣고, 이제 몇 줄인지.
pub fn add(name: &str, more: More) -> Result<usize, String> { put(&mut open()?, name, more) }

pub fn list() -> Result<Value, String> { names(&open()?) }

pub fn read(id: i64) -> Result<Value, String> { sheet(&open()?, id) }

pub fn read_name(name: &str) -> Result<Value, String> {
    let c = open()?;
    let (id, _) = find(&c, name)?.ok_or_else(|| format!("없는 표: {name}"))?;
    sheet(&c, id)
}

/// 명령마다 마지막으로 된 때(ms). 사용자가 보이는 줄을 지웠어도 센다.
fn last(c: &Connection) -> Result<BTreeMap<String, u64>, String> {
    let mut q = c.prepare("SELECT r.cells ->> 0, max(r.at) FROM rows r JOIN sheets s ON s.id = r.sheet WHERE s.name = ?1 AND r.cells ->> 1 = '완료' GROUP BY 1").map_err(e)?;
    let v = q.query_map([LOG], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64))).map_err(e)?;
    v.collect::<Result<_, _>>().map_err(e)
}

/// `since`(ms) 뒤로 몇 번 돌려 몇 번 멈췄는지.
fn stops(c: &Connection, name: &str, since: u64) -> Result<(u32, u32), String> {
    c.query_row("SELECT count(*), coalesce(sum(r.cells ->> 1 = '멈춤'), 0) FROM rows r JOIN sheets s ON s.id = r.sheet WHERE s.name = ?1 AND r.cells ->> 0 = ?2 AND r.at > ?3",
        params![LOG, name, since as i64], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)
}

pub fn last_runs() -> BTreeMap<String, u64> { open().and_then(|c| last(&c)).unwrap_or_default() }

pub fn stops_since(name: &str, since: u64) -> (u32, u32) { open().and_then(|c| stops(&c, name, since)).unwrap_or_default() }

/// 줄 하나를 지우거나 되살린다.
pub fn hide(row: i64, gone: bool) -> Result<(), String> {
    let n = open()?.execute("UPDATE rows SET gone = ?2 WHERE id = ?1", params![row, if gone { now() } else { 0 }]).map_err(e)?;
    if n == 1 { Ok(()) } else { Err("없는 줄".into()) }
}

/// 표를 치운다. 같은 이름으로 다시 만들면 새 표가 된다.
pub fn remove(name: &str) -> Result<(), String> {
    let n = open()?.execute("UPDATE sheets SET gone = ?2 WHERE name = ?1 AND gone = 0", params![name, now()]).map_err(e)?;
    if n == 1 { Ok(()) } else { Err(format!("없는 표: {name}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn more(s: &str) -> More { serde_json::from_str(s).unwrap() }

    #[test]
    fn rows_pile_up_and_columns_grow() {
        let mut c = open_at(Path::new(":memory:")).unwrap();
        assert_eq!(put(&mut c, "가격", more(r#"{"cols":["상품","가격"],"rows":[["물",900],["빵","2,900원"]]}"#)), Ok(2));
        assert_eq!(put(&mut c, "가격", more(r#"{"rows":[["우유",3000]]}"#)), Ok(3));
        // 칸의 차례가 달라도 이름대로, 새 칸은 뒤에
        assert_eq!(put(&mut c, "가격", more(r#"{"cols":["가격","링크","상품"],"rows":[[100,"https://a.test","껌"]]}"#)), Ok(4));
        let id = names(&c).unwrap()[0]["id"].as_i64().unwrap();
        let v = sheet(&c, id).unwrap();
        assert_eq!(v["cols"], json!(["상품", "가격", "링크"]));
        assert_eq!(v["rows"][0]["v"], json!(["껌", 100, "https://a.test"]));
        assert_eq!(v["rows"][3]["v"], json!(["물", 900]));
    }

    #[test]
    fn runs_are_counted_even_when_hidden() {
        let mut c = open_at(Path::new(":memory:")).unwrap();
        assert!(last(&c).unwrap().is_empty() && stops(&c, "가", 0) == Ok((0, 0)));
        put(&mut c, LOG, more(r#"{"cols":["명령","상태"],"rows":[["가","완료"],["가","멈춤"],["나","멈춤"],["가","승인 대기"]]}"#)).unwrap();
        c.execute("UPDATE rows SET gone = 1, at = id * 10", []).unwrap();
        assert_eq!(last(&c).unwrap(), BTreeMap::from([("가".to_string(), 10)]));
        assert_eq!((stops(&c, "가", 0), stops(&c, "가", 10), stops(&c, "가", 20)), (Ok((3, 1)), Ok((2, 1)), Ok((1, 0))));
    }

    #[test]
    fn bad_rows_leave_nothing() {
        let mut c = open_at(Path::new(":memory:")).unwrap();
        for (s, why) in [
            (r#"{"rows":[[1]]}"#, "cols가 필요"), (r#"{"cols":["a"],"rows":[]}"#, "1줄부터"), (r#"{"cols":["a","a"],"rows":[[1]]}"#, "같은 칸"),
            (r#"{"cols":["a"],"rows":[[1],[1,2]]}"#, "2번째 줄"), (r#"{"cols":["a"],"rows":[[{"b":1}]]}"#, "짧은 글이나"),
        ] { let x = put(&mut c, "표", more(s)).unwrap_err(); assert!(x.contains(why), "{s}: {x}"); }
        assert!(put(&mut c, "", more(r#"{"cols":["a"],"rows":[[1]]}"#)).is_err());
        assert_eq!(names(&c).unwrap(), json!([]));
    }
}

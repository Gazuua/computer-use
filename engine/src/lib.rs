pub mod chrome;
pub mod clock;
pub mod desk;
pub mod droid;
pub mod eye;
pub mod hand;
pub mod input;
pub mod lane;
pub mod notice;
pub mod phone;
pub mod pick;
pub mod policy;
pub mod proto;
pub mod saved;
pub mod sheets;
pub mod shot;
pub mod uia;
pub mod win;
pub mod worker;

pub const PIPE: &str = r"\\.\pipe\pc-engine";

/// 폰과 이어 주는 중계가 쓰는 폴더. 보통 권한으로 쓰므로 여기 있는 것은 그대로 믿지 않는다.
pub fn relay_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("pc-relay")
}

/// 폰이 받을 수 있는 앱의 버전 번호와 이름 (tools/apk.mjs가 적는다). `app`은 승인, `ctl`은 폰 조작.
pub fn phone_app(name: &str) -> Option<(u64, String)> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(relay_dir().join(format!("app/{name}.json"))).ok()?).ok()?;
    Some((v["code"].as_u64()?, v["version"].as_str().unwrap_or("").into()))
}

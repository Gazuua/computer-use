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
pub mod shot;
pub mod uia;
pub mod win;
pub mod worker;

pub const PIPE: &str = r"\\.\pipe\pc-engine";

/// 폰과 이어 주는 중계가 쓰는 폴더. 보통 권한으로 쓰므로 여기 있는 것은 그대로 믿지 않는다.
pub fn relay_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("pc-relay")
}

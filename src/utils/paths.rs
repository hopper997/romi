//! 数据目录与日志目录。用平台约定的位置，不引 dirs crate。

use std::path::PathBuf;

/// 数据目录。
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    let base = PathBuf::from(std::env::var_os("HOME").expect("没有 HOME"))
        .join("Library/Application Support");
    #[cfg(target_os = "windows")]
    let base = PathBuf::from(std::env::var_os("APPDATA").expect("没有 APPDATA"));
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let base = PathBuf::from(std::env::var_os("HOME").expect("没有 HOME")).join(".local/share");
    base.join("romi")
}

/// 日志目录。**不放 /tmp** —— 那儿重启就清空，7 天保留没有意义。
pub fn log_dir() -> PathBuf {
    data_dir().join("logs")
}

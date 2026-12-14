//! 时间戳与本地时区偏移。日志的日期/时刻用这里的偏移算。

use std::sync::OnceLock;

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

static OFFSET: OnceLock<::time::UtcOffset> = OnceLock::new();

/// 取一次本地时区偏移存起来。**必须在 main 的第一行调用**：
/// time crate 在多线程进程里故意拒绝查本地时区（返回 Err），只有还没起线程时才拿得到。
/// 拿不到就退回 UTC —— 日志时间差几小时也比分不出日期强。
pub fn init_local_offset() {
    let off = ::time::UtcOffset::current_local_offset().unwrap_or(::time::UtcOffset::UTC);
    let _ = OFFSET.set(off);
}

pub fn local_offset() -> ::time::UtcOffset {
    *OFFSET.get().unwrap_or(&::time::UtcOffset::UTC)
}

#[cfg(test)]
mod tests {
    /// 没初始化偏移时按 UTC 算，纪元零点就是 1970-01-01 00:00:00。
    #[test]
    fn test_local_offset_defaults_to_utc() {
        let dt = ::time::OffsetDateTime::from_unix_timestamp(0)
            .unwrap()
            .to_offset(super::local_offset());
        assert_eq!(dt.year(), 1970);
        assert_eq!(dt.hour(), 0);
    }
}

//! 失败要留痕。调用点大量是 `let _ = db.xxx()` / `if x.is_ok()`，
//! 那些地方错误被直接丢掉，用户看到「点了没反应」而日志里一个字都没有。
//! **在操作的唯一出口记一次**，比在十几个调用点各补一遍省事，也不会漏。

/// 失败时记 error 再把原 Result 交回去 —— 调用方该怎么处理还怎么处理，
/// 这里只负责让失败可见。`what` 是给人看的一句话（带 id / 键名）。
pub fn checked<T, E: std::fmt::Display>(what: String, r: Result<T, E>) -> Result<T, E> {
    if let Err(e) = &r {
        log::error!("{what}失败: {e}");
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 只记日志，不许改变结果 —— 成功值要原样传回，Err 也要原样传回。
    #[test]
    fn test_checked_passes_result_through() {
        assert_eq!(checked("成功".into(), Ok::<_, String>(7)).unwrap(), 7);
        let e = checked("失败".into(), Err::<i32, _>("磁盘满了".to_string())).unwrap_err();
        assert_eq!(e, "磁盘满了");
    }
}

//! 单实例锁：数据目录下一个锁文件，`File::try_lock`（std，Windows 走 LockFileEx、
//! mac 走 flock）。进程退出/崩溃时 OS 自动释放，不会留死锁。
//! 返回的 File 必须活到程序结束 —— drop 即解锁，和 _watch/_tray 同一个生命周期坑。

use std::fs::File;
use std::path::Path;

/// 拿到锁返回 File（持有它！）；已有实例在跑返回 None。
pub fn single_instance(dir: &Path) -> Option<File> {
    let f = File::create(dir.join("romi.lock")).ok()?;
    f.try_lock().ok().map(|()| f)
}

#[cfg(test)]
mod tests {
    /// 同一把锁第二次拿必须失败 —— 这正是双击第二次 exe 时走的路径。
    #[test]
    fn test_second_lock_fails() {
        let dir = std::env::temp_dir().join(format!("romi-lock-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = super::single_instance(&dir);
        assert!(first.is_some(), "第一次拿锁应成功");
        assert!(
            super::single_instance(&dir).is_none(),
            "持有期间第二次应失败"
        );
        drop(first);
        assert!(super::single_instance(&dir).is_some(), "释放后应能再拿");
        std::fs::remove_dir_all(&dir).ok();
    }
}
